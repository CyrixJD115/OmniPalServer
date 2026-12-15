//! The persisted instance data model: per-instance resource policies, user
//! quotas, Docker options, Palworld settings, access entries, and the
//! `InstanceRecord` that serializes to `instances.yaml`.

use omnipal_core::paths::InstancePaths;
use serde::{Deserialize, Serialize};

/// Hard per-instance resource limits applied as container limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResourcePolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpus: Option<f64>,
}

impl ResourcePolicy {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(mb) = self.memory_mb {
            anyhow::ensure!(
                (1024..=1_048_576).contains(&mb),
                "memory limit must be between 1024 MiB and 1 TiB"
            );
        }
        if let Some(cpus) = self.cpus {
            anyhow::ensure!(
                (0.5..=256.0).contains(&cpus),
                "cpu limit must be between 0.5 and 256"
            );
        }
        Ok(())
    }
    pub fn is_unlimited(&self) -> bool {
        self.memory_mb.is_none() && self.cpus.is_none()
    }
}

/// Aggregate ceilings for one panel user. `None` = unlimited. Enforced at
/// instance create/update time while the manager write lock is held, so
/// concurrent requests cannot race past the check.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UserQuotas {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_instances: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpus: Option<f64>,
}

impl UserQuotas {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(n) = self.max_instances {
            anyhow::ensure!(n > 0, "max_instances must be at least 1");
        }
        if let Some(mb) = self.memory_mb {
            anyhow::ensure!(mb >= 1024, "memory quota must be at least 1024 MiB");
        }
        if let Some(c) = self.cpus {
            anyhow::ensure!(c >= 0.5, "cpu quota must be at least 0.5");
        }
        Ok(())
    }
    /// Check a user's aggregate allocation, plus one instance about to be
    /// created, against these ceilings. An instance WITHOUT a limit counts
    /// as unbounded: it can use the whole host, so it can never fit inside a
    /// finite quota (counting it as zero let unlimited instances slip past).
    pub fn check(&self, owned: &[&InstanceRecord], extra: ResourcePolicy) -> anyhow::Result<()> {
        if let Some(max) = self.max_instances {
            anyhow::ensure!(
                owned.len() < max as usize,
                "instance quota reached (max {max})"
            );
        }
        let memory = sum_memory(
            owned
                .iter()
                .map(|r| r.resources.memory_mb)
                .chain([extra.memory_mb]),
        );
        let cpus = sum_cpus(owned.iter().map(|r| r.resources.cpus).chain([extra.cpus]));
        self.ensure_within(memory, cpus)
    }
    /// Check a user's aggregate allocation after an edit (the edited record
    /// is already part of `owned`).
    pub fn check_totals(&self, owned: &[&InstanceRecord]) -> anyhow::Result<()> {
        let memory = sum_memory(owned.iter().map(|r| r.resources.memory_mb));
        let cpus = sum_cpus(owned.iter().map(|r| r.resources.cpus));
        self.ensure_within(memory, cpus)
    }
    fn ensure_within(&self, memory: Option<u64>, cpus: Option<f64>) -> anyhow::Result<()> {
        if let Some(limit) = self.memory_mb {
            match memory {
                Some(total) => anyhow::ensure!(
                    total <= limit,
                    "memory quota exceeded: {total} MiB allocated > {limit} MiB"
                ),
                None => anyhow::bail!(
                    "memory quota of {limit} MiB cannot cover an instance without a memory limit"
                ),
            }
        }
        if let Some(limit) = self.cpus {
            match cpus {
                Some(total) => anyhow::ensure!(
                    total <= limit + 1e-9,
                    "cpu quota exceeded: {total:.2} allocated > {limit:.2}"
                ),
                None => anyhow::bail!(
                    "cpu quota of {limit:.2} cannot cover an instance without a cpu limit"
                ),
            }
        }
        Ok(())
    }
    /// The limits a NEW instance gets when its creator may not choose them:
    /// for each quota'd dimension, an even share of what is left across the
    /// remaining instance slots (all of it when there is no instance cap).
    /// Dimensions without a quota stay unlimited, as the owner configured.
    pub fn default_share(&self, owned: &[&InstanceRecord]) -> anyhow::Result<ResourcePolicy> {
        if let Some(max) = self.max_instances {
            anyhow::ensure!(
                owned.len() < max as usize,
                "instance quota reached (max {max})"
            );
        }
        let slots =
            self.max_instances
                .map_or(1, |m| (m as usize).saturating_sub(owned.len()).max(1)) as f64;
        let memory_mb = match self.memory_mb {
            None => None,
            Some(limit) => {
                let used = sum_memory(owned.iter().map(|r| r.resources.memory_mb)).ok_or_else(
                    || anyhow::anyhow!("an existing instance has no memory limit, so the memory quota is used up; ask a panel owner to set limits"),
                )?;
                let share = (limit.saturating_sub(used) as f64 / slots).floor() as u64;
                anyhow::ensure!(
                    share >= 1024,
                    "memory quota exhausted: {used} of {limit} MiB already allocated"
                );
                Some(share)
            }
        };
        let cpus = match self.cpus {
            None => None,
            Some(limit) => {
                let used = sum_cpus(owned.iter().map(|r| r.resources.cpus)).ok_or_else(|| {
                    anyhow::anyhow!("an existing instance has no cpu limit, so the cpu quota is used up; ask a panel owner to set limits")
                })?;
                // Half-core steps keep the value readable and inside the quota.
                let share = (((limit - used).max(0.0) / slots) * 2.0).floor() / 2.0;
                anyhow::ensure!(
                    share >= 0.5,
                    "cpu quota exhausted: {used:.2} of {limit:.2} cpus already allocated"
                );
                Some(share)
            }
        };
        Ok(ResourcePolicy { memory_mb, cpus })
    }
}

/// Sum of memory limits; `None` when any of them is unlimited.
fn sum_memory(mut values: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    values.try_fold(0u64, |acc, v| v.map(|v| acc.saturating_add(v)))
}

/// Sum of cpu limits; `None` when any of them is unlimited.
fn sum_cpus(mut values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values.try_fold(0.0f64, |acc, v| v.map(|v| acc + v))
}

/// Transport of one published port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortProto {
    #[default]
    Tcp,
    Udp,
}

impl PortProto {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

/// One extra port published on the instance's container, beyond the game
/// and query ports: RCON, the official REST API, or a second host address
/// for the same container port (PalDefender's API lives on the REST port,
/// so `host: 17994, container: 17993` gives it its own external address).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortPublish {
    /// Port on the host (or on `bind_ip`).
    pub host: u16,
    /// Port inside the container; the same as `host` when omitted.
    #[serde(default)]
    pub container: u16,
    #[serde(default)]
    pub proto: PortProto,
}

impl PortPublish {
    /// The container port, `host` when it was left out.
    pub fn container_port(&self) -> u16 {
        if self.container == 0 {
            self.host
        } else {
            self.container
        }
    }
    /// Parse `host[:container][/tcp|udp]`, e.g. `17993`, `17994:17993` or
    /// `27015/udp`. The protocol defaults to TCP.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let text = text.trim();
        let (ports, proto) = match text.rsplit_once('/') {
            Some((ports, proto)) => (
                ports,
                match proto.trim().to_ascii_lowercase().as_str() {
                    "tcp" => PortProto::Tcp,
                    "udp" => PortProto::Udp,
                    _ => anyhow::bail!("extra port '{text}': the protocol must be tcp or udp"),
                },
            ),
            None => (text, PortProto::Tcp),
        };
        let number = |p: &str| {
            p.trim()
                .parse::<u16>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| anyhow::anyhow!("extra port '{text}' must look like host[:container][/tcp|udp] with ports 1..65535"))
        };
        let (host, container) = match ports.split_once(':') {
            Some((h, c)) => (number(h)?, number(c)?),
            None => {
                let n = number(ports)?;
                (n, n)
            }
        };
        Ok(Self {
            host,
            container,
            proto,
        })
    }
    /// `host:container/proto`, the `docker run -p` spec without a bind IP.
    pub fn spec(&self) -> String {
        format!(
            "{}:{}/{}",
            self.host,
            self.container_port(),
            self.proto.as_str()
        )
    }
}

/// Most extra ports one instance may publish.
pub const MAX_EXTRA_PORTS: usize = 16;

/// Who can reach one of an instance's container ports from outside the
/// container. The panel itself never needs a published port: it reaches the
/// REST API and RCON through `docker exec`, so `Internal` keeps every panel
/// feature working.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Exposure {
    /// Not published: reachable only inside the container.
    #[default]
    Internal,
    /// Published on 127.0.0.1: programs on this host only.
    Local,
    /// Published on the instance's bind IP, or on every interface when none
    /// is set. Reaching it from the internet still needs a port forward.
    Public,
}

impl Exposure {
    pub fn public() -> Self {
        Self::Public
    }
    pub fn is_published(self) -> bool {
        self != Self::Internal
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Local => "local",
            Self::Public => "public",
        }
    }
    /// The host address Docker publishes on: `None` = every interface.
    /// `None` is also returned for `Internal`, which publishes nothing.
    pub fn host_ip(self, bind_ip: Option<&str>) -> Option<std::net::IpAddr> {
        match self {
            Self::Internal => None,
            Self::Local => Some(std::net::Ipv4Addr::LOCALHOST.into()),
            Self::Public => bind_ip.and_then(|ip| ip.trim().parse().ok()),
        }
    }
}

/// A TCP service inside the container whose exposure the operator picks
/// (the game's REST API, RCON). The container-side port is the one the
/// game's PalWorldSettings.ini configures; `host_port` is where it appears
/// on the host when published.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServicePort {
    #[serde(default)]
    pub expose: Exposure,
    /// Host-side port. Required (non-zero) when `expose` publishes it.
    #[serde(default)]
    pub host_port: u16,
}

/// The game's REST API (`RESTAPIPort`).
pub const SERVICE_REST: &str = "REST API";
/// The game's RCON (`RCONPort`).
pub const SERVICE_RCON: &str = "RCON";

/// Per-instance Docker options. Optional: every field falls back to the
/// panel-level defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerConfig {
    /// Image override; `None` uses the panel default
    /// (`omnipal-palworld:psp-…`, built from the vendored
    /// psp-palworld-server tree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Extra `-v` bind mounts applied verbatim, one `host:container[:opts]`
    /// spec each. Host paths require `DOCKER_ALLOW_HOST_MOUNTS`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_mounts: Vec<String>,
    /// The address `Public` ports are published on (e.g. a tailscale
    /// address). Empty/None publishes them on every interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind_ip: Option<String>,
    /// Extra ports published on the container (aliases, mod ports), on
    /// `bind_ip` like the game ports. Applied at the next container start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_ports: Vec<PortPublish>,
    /// Who can reach the game (join) port. Public by default: players need it.
    #[serde(default = "Exposure::public")]
    pub game_expose: Exposure,
    /// Who can reach the Steam query port. Public by default.
    #[serde(default = "Exposure::public")]
    pub query_expose: Exposure,
    /// The game's REST API: inside the container only by default.
    #[serde(default)]
    pub rest: ServicePort,
    /// RCON: inside the container only by default.
    #[serde(default)]
    pub rcon: ServicePort,
}

impl Default for DockerConfig {
    fn default() -> Self {
        Self {
            image: None,
            extra_mounts: Vec::new(),
            bind_ip: None,
            extra_ports: Vec::new(),
            game_expose: Exposure::Public,
            query_expose: Exposure::Public,
            rest: ServicePort::default(),
            rcon: ServicePort::default(),
        }
    }
}

impl DockerConfig {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(image) = &self.image {
            anyhow::ensure!(
                !image.trim().is_empty() && !image.contains(char::is_whitespace),
                "docker image must be a single non-empty reference"
            );
        }
        for spec in &self.extra_mounts {
            let parts: Vec<&str> = spec.split(':').collect();
            anyhow::ensure!(
                (2..=3).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty()),
                "extra mount '{spec}' must look like host:container[:opts]"
            );
            anyhow::ensure!(
                !spec.chars().any(char::is_whitespace),
                "extra mount '{spec}' must not contain whitespace"
            );
            anyhow::ensure!(
                parts[1].starts_with('/'),
                "extra mount '{spec}' container path must be absolute"
            );
        }
        if let Some(ip) = &self.bind_ip {
            // Parsed, not just non-empty: this string goes into -p argv.
            anyhow::ensure!(
                ip.parse::<std::net::IpAddr>().is_ok(),
                "docker bind_ip must be an IP address (e.g. 100.64.0.5 or 127.0.0.1)"
            );
        }
        anyhow::ensure!(
            self.extra_ports.len() <= MAX_EXTRA_PORTS,
            "at most {MAX_EXTRA_PORTS} extra ports may be published"
        );
        let mut seen = std::collections::HashSet::new();
        for p in &self.extra_ports {
            anyhow::ensure!(
                p.host > 0,
                "extra port {} needs a host port above 0",
                p.spec()
            );
            anyhow::ensure!(
                seen.insert((p.host, p.proto)),
                "host port {}/{} is published twice",
                p.host,
                p.proto.as_str()
            );
        }
        for (name, service) in [(SERVICE_REST, &self.rest), (SERVICE_RCON, &self.rcon)] {
            anyhow::ensure!(
                !service.expose.is_published() || service.host_port > 0,
                "the {name} is exposed but has no host port; pick one between 1 and 65535"
            );
        }
        Ok(())
    }

    /// The services exposed beyond this host's loopback or the container:
    /// REST/RCON published `Local` or `Public`, by name.
    pub fn exposed_services(&self) -> Vec<(&'static str, Exposure, u16)> {
        [(SERVICE_REST, self.rest), (SERVICE_RCON, self.rcon)]
            .into_iter()
            .filter(|(_, s)| s.expose.is_published())
            .map(|(n, s)| (n, s.expose, s.host_port))
            .collect()
    }
}

/// One port an instance's container publishes on the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostPublish {
    /// What it is: "game", "query", "REST API", "RCON" or "extra".
    pub label: &'static str,
    /// Host address; `None` = every interface.
    pub ip: Option<std::net::IpAddr>,
    pub host: u16,
    /// Container-side port; `None` for the REST API and RCON, whose
    /// container port lives in PalWorldSettings.ini.
    pub container: Option<u16>,
    pub proto: PortProto,
}

impl HostPublish {
    /// The `docker run -p` value: `[ip:]host:container/proto`, IPv6
    /// addresses bracketed. `container_fallback` fills in a REST/RCON
    /// container port (from PalWorldSettings.ini).
    pub fn spec(&self, container_fallback: u16) -> String {
        let prefix = match self.ip {
            None => String::new(),
            Some(std::net::IpAddr::V4(ip)) => format!("{ip}:"),
            Some(std::net::IpAddr::V6(ip)) => format!("[{ip}]:"),
        };
        format!(
            "{prefix}{}:{}/{}",
            self.host,
            self.container.unwrap_or(container_fallback),
            self.proto.as_str()
        )
    }
}

/// Every port a container with these options publishes on the host: game
/// and query (UDP) unless kept internal, the REST API and RCON (TCP) when
/// exposed, then the extra ports (on the bind IP).
pub fn publishes_for(docker: &DockerConfig, game_port: u16, query_port: u16) -> Vec<HostPublish> {
    let bind = docker.bind_ip.as_deref();
    let mut out = Vec::new();
    if docker.game_expose.is_published() {
        out.push(HostPublish {
            label: "game",
            ip: docker.game_expose.host_ip(bind),
            host: game_port,
            container: Some(game_port),
            proto: PortProto::Udp,
        });
    }
    if query_port > 0 && docker.query_expose.is_published() {
        out.push(HostPublish {
            label: "query",
            ip: docker.query_expose.host_ip(bind),
            host: query_port,
            container: Some(query_port),
            proto: PortProto::Udp,
        });
    }
    for (label, service) in [(SERVICE_REST, docker.rest), (SERVICE_RCON, docker.rcon)] {
        if service.expose.is_published() {
            out.push(HostPublish {
                label,
                ip: service.expose.host_ip(bind),
                host: service.host_port,
                container: None,
                proto: PortProto::Tcp,
            });
        }
    }
    let extra_ip = bind.and_then(|ip| ip.trim().parse().ok());
    for p in &docker.extra_ports {
        out.push(HostPublish {
            label: "extra",
            ip: extra_ip,
            host: p.host,
            container: Some(p.container_port()),
            proto: p.proto,
        });
    }
    out
}

/// The Palworld-specific per-instance configuration: launch flags, UE4SS,
/// environment passthrough, and update behaviour. Everything else lives in
/// `PalWorldSettings.ini`, which the panel owns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PalworldInstanceConfig {
    /// Locale for the container (`TZ`).
    pub timezone: String,
    /// Join ports. The game port is also the ini's `PublicPort`.
    pub query_port: u16,
    pub flags: crate::palworld::flags::LaunchFlags,
    pub enable_ue4ss: bool,
    pub ue4ss_version: String,
    pub ue4ss_force_update: bool,
    /// psp log pipeline (`LOG_FILTER_ENABLED`, `LOG_FORMAT_TYPE`).
    pub log_filter: bool,
    pub log_format: String,
    /// Optional Discord webhook passthrough (psp's Discord events).
    pub discord_webhook_url: Option<String>,
    /// Steam credentials for pinned-manifest installs; kept here because
    /// the instance dir is panel-private (never exposed via the file APIs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_password: Option<String>,
}

impl Default for PalworldInstanceConfig {
    fn default() -> Self {
        Self {
            timezone: "UTC".into(),
            query_port: 27015,
            flags: crate::palworld::flags::LaunchFlags::default(),
            enable_ue4ss: true,
            ue4ss_version: crate::palworld::ue4ss::DEFAULT_UE4SS_VERSION.into(),
            ue4ss_force_update: false,
            log_filter: true,
            log_format: "default".into(),
            discord_webhook_url: None,
            steam_username: None,
            steam_password: None,
        }
    }
}

impl PalworldInstanceConfig {
    pub fn validate(&self) -> anyhow::Result<()> {
        self.flags.validate()?;
        anyhow::ensure!(
            !self.ue4ss_version.trim().is_empty(),
            "ue4ss_version must not be empty"
        );
        if let Some(url) = &self.discord_webhook_url {
            anyhow::ensure!(
                url.starts_with("https://"),
                "discord_webhook_url must be an https URL"
            );
        }
        match (self.steam_username.is_some(), self.steam_password.is_some()) {
            (true, true) | (false, false) => Ok(()),
            (true, false) => anyhow::bail!("steam_password is required with steam_username"),
            (false, true) => anyhow::bail!("steam_username is required with steam_password"),
        }
    }

    /// Summary for the API (credentials redacted).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "timezone": self.timezone,
            "query_port": self.query_port,
            "flags": self.flags.to_json(),
            "enable_ue4ss": self.enable_ue4ss,
            "ue4ss_version": self.ue4ss_version,
            "ue4ss_force_update": self.ue4ss_force_update,
            "log_filter": self.log_filter,
            "log_format": self.log_format,
            "discord_webhook_url": self.discord_webhook_url.as_ref().map(|_| "••••••"),
            "steam_configured": self.steam_username.is_some(),
        })
    }
}

/// Instance access uses the SAME role catalog as global roles.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AccessEntry {
    pub user: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    /// Legacy field from the Bedrock panel; consumed on load, never written.
    #[serde(default, skip_serializing)]
    pub level: Option<String>,
}
impl AccessEntry {
    pub fn roles(&self) -> &[String] {
        &self.roles
    }
    /// Map a legacy view/manage level onto catalog roles and drop the field.
    pub fn normalized(mut self) -> Self {
        if self.roles.is_empty()
            && let Some(level) = self.level.as_deref()
        {
            self.roles = match level.trim().to_ascii_lowercase().as_str() {
                "manage" => vec!["instance-manager".into()],
                _ => vec!["viewer".into()],
            };
        }
        self.level = None;
        self
    }
}

fn default_game_port() -> u16 {
    8211
}

/// Everything the panel persists about one instance. The running services
/// are built from this record; identity fields never change after creation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct InstanceRecord {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub created_at: String,
    /// Game (UDP) port; also written into the ini as `PublicPort`.
    #[serde(default = "default_game_port")]
    pub port: u16,
    #[serde(default)]
    pub docker: Option<DockerConfig>,
    #[serde(default)]
    pub resources: ResourcePolicy,
    #[serde(default)]
    pub palworld: PalworldInstanceConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub access: Vec<AccessEntry>,
    /// Start this instance when the panel starts.
    #[serde(default)]
    pub autostart: bool,
}

impl InstanceRecord {
    pub fn paths(&self, data_dir: &std::path::Path) -> InstancePaths {
        InstancePaths::new(data_dir, &self.id)
    }
    /// The instance's Docker options, defaults filled in.
    pub fn docker_config(&self) -> DockerConfig {
        self.docker.clone().unwrap_or_default()
    }
    /// Every port this instance's container publishes on the host, with its
    /// address: game and query (UDP) unless kept internal, the REST API and
    /// RCON (TCP) when exposed, then the extra ports.
    pub fn publishes(&self) -> Vec<HostPublish> {
        publishes_for(&self.docker_config(), self.port, self.palworld.query_port)
    }
    /// Every `(host port, protocol)` this instance's container publishes.
    pub fn host_ports(&self) -> Vec<(u16, PortProto)> {
        self.publishes()
            .into_iter()
            .map(|p| (p.host, p.proto))
            .collect()
    }
    /// The `(host port, protocol)` of each extra port only.
    pub fn extra_host_ports(&self) -> Vec<(u16, PortProto)> {
        self.docker
            .as_ref()
            .map(|d| d.extra_ports.iter().map(|p| (p.host, p.proto)).collect())
            .unwrap_or_default()
    }
    /// Ports of this one instance that collide with each other: the game and
    /// query ports share the container's network (published or not), and no
    /// host port may be published twice on one protocol.
    pub fn validate_ports(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.port == 0 || self.port != self.palworld.query_port,
            "the game port and the query port must differ (both are UDP port {})",
            self.port
        );
        let mut seen: Vec<&HostPublish> = Vec::new();
        let published = self.publishes();
        for p in &published {
            if p.host == 0 {
                // Auto-allocated later (game/query on create).
                continue;
            }
            if let Some(first) = seen.iter().find(|s| s.host == p.host && s.proto == p.proto) {
                anyhow::bail!(
                    "host port {}/{} is used twice by this instance (the {} port and the {} port)",
                    p.host,
                    p.proto.as_str(),
                    first.label,
                    p.label
                );
            }
            seen.push(p);
        }
        Ok(())
    }
    /// The access entry for one user, if any.
    pub fn access_entry(&self, user: &str) -> Option<&AccessEntry> {
        self.access.iter().find(|a| a.user == user)
    }
    /// Drop the legacy level field from every entry (call after loading).
    pub fn normalized(mut self) -> Self {
        self.access = self
            .access
            .drain(..)
            .map(AccessEntry::normalized)
            .filter(|a| !a.roles.is_empty())
            .collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_policy_validation() {
        assert!(
            ResourcePolicy {
                memory_mb: Some(4096),
                cpus: Some(4.0)
            }
            .validate()
            .is_ok()
        );
        // Palworld needs at least a few GiB; tiny limits are refused.
        assert!(
            ResourcePolicy {
                memory_mb: Some(64),
                cpus: None
            }
            .validate()
            .is_err()
        );
        assert!(
            ResourcePolicy {
                memory_mb: None,
                cpus: Some(0.01)
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn quota_check_sums_owned_instances() {
        let record = |id: &str, mem, cpus| InstanceRecord {
            id: id.into(),
            name: id.to_uppercase(),
            owner: "u".into(),
            created_at: String::new(),
            port: 8211,
            docker: None,
            resources: ResourcePolicy {
                memory_mb: mem,
                cpus,
            },
            palworld: PalworldInstanceConfig::default(),
            access: vec![],
            autostart: false,
        };
        let owned = [
            record("a", Some(8192), Some(4.0)),
            record("b", Some(4096), Some(2.0)),
        ];
        let refs: Vec<&InstanceRecord> = owned.iter().collect();
        assert!(
            UserQuotas {
                max_instances: Some(2),
                memory_mb: Some(16384),
                cpus: Some(8.0)
            }
            .check(&refs, ResourcePolicy::default())
            .is_err()
        );
        assert!(
            UserQuotas {
                max_instances: Some(3),
                memory_mb: Some(12288),
                cpus: Some(6.0)
            }
            .check(
                &refs,
                ResourcePolicy {
                    memory_mb: Some(1024),
                    cpus: None
                }
            )
            .is_err()
        );
    }

    #[test]
    fn unlimited_instances_cannot_hide_inside_a_quota() {
        let mut r = InstanceRecord {
            id: "a".into(),
            name: "A".into(),
            owner: "u".into(),
            created_at: String::new(),
            port: 8211,
            docker: None,
            resources: ResourcePolicy::default(),
            palworld: PalworldInstanceConfig::default(),
            access: vec![],
            autostart: false,
        };
        let quota = UserQuotas {
            max_instances: None,
            memory_mb: Some(8192),
            cpus: None,
        };
        // An unlimited new instance against a memory quota is refused.
        assert!(quota.check(&[], ResourcePolicy::default()).is_err());
        // So is an edit that clears the limit.
        assert!(quota.check_totals(&[&r]).is_err());
        r.resources.memory_mb = Some(4096);
        assert!(quota.check_totals(&[&r]).is_ok());
        // Dimensions without a quota stay free.
        assert!(
            UserQuotas::default()
                .check(&[&r], ResourcePolicy::default())
                .is_ok()
        );
    }

    #[test]
    fn default_share_splits_what_is_left() {
        let quota = UserQuotas {
            max_instances: Some(2),
            memory_mb: Some(16384),
            cpus: Some(4.0),
        };
        let first = quota.default_share(&[]).unwrap();
        assert_eq!(first.memory_mb, Some(8192));
        assert_eq!(first.cpus, Some(2.0));
        let r = InstanceRecord {
            id: "a".into(),
            name: "A".into(),
            owner: "u".into(),
            created_at: String::new(),
            port: 8211,
            docker: None,
            resources: first,
            palworld: PalworldInstanceConfig::default(),
            access: vec![],
            autostart: false,
        };
        let second = quota.default_share(&[&r]).unwrap();
        assert_eq!(second.memory_mb, Some(8192));
        assert!(quota.check(&[&r], second).is_ok());
        // No quota at all: no limits are invented.
        assert_eq!(
            UserQuotas::default().default_share(&[]).unwrap(),
            ResourcePolicy::default()
        );
        // A full instance cap is reported before any arithmetic.
        let full = UserQuotas {
            max_instances: Some(1),
            ..quota
        };
        assert!(full.default_share(&[&r]).is_err());
    }

    #[test]
    fn docker_config_validation() {
        let ok = DockerConfig {
            image: Some("omnipal-palworld:custom".into()),
            extra_mounts: vec!["/a:/b:ro".into(), "/c:/d".into()],
            bind_ip: Some("100.64.0.5".into()),
            extra_ports: vec![
                PortPublish {
                    host: 17992,
                    container: 0,
                    proto: PortProto::Tcp,
                },
                PortPublish {
                    host: 17994,
                    container: 17993,
                    proto: PortProto::Tcp,
                },
            ],
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
        assert_eq!(ok.extra_ports[0].spec(), "17992:17992/tcp");
        assert_eq!(ok.extra_ports[1].spec(), "17994:17993/tcp");
        // The same host port twice on one protocol is refused; tcp and udp
        // are different ports.
        let mut twice = ok.clone();
        twice.extra_ports.push(PortPublish {
            host: 17992,
            container: 17999,
            proto: PortProto::Tcp,
        });
        assert!(twice.validate().is_err());
        twice.extra_ports.last_mut().unwrap().proto = PortProto::Udp;
        assert!(twice.validate().is_ok());
        assert_eq!(
            PortPublish::parse("17993").unwrap().spec(),
            "17993:17993/tcp"
        );
        assert_eq!(
            PortPublish::parse(" 17994:17993/TCP ").unwrap().spec(),
            "17994:17993/tcp"
        );
        assert_eq!(
            PortPublish::parse("25575/udp").unwrap().spec(),
            "25575:25575/udp"
        );
        for bad in ["", "abc", "0", "70000", "1:2:3", "17993/sctp", ":17993"] {
            assert!(
                PortPublish::parse(bad).is_err(),
                "{bad:?} should be refused"
            );
        }
        let mut zero = DockerConfig::default();
        zero.extra_ports.push(PortPublish {
            host: 0,
            container: 1,
            proto: PortProto::Tcp,
        });
        assert!(zero.validate().is_err());
        assert!(DockerConfig::default().validate().is_ok());
        assert!(
            DockerConfig {
                image: Some("two words".into()),
                extra_mounts: vec![],
                bind_ip: None,
                extra_ports: vec![],
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            DockerConfig {
                image: None,
                extra_mounts: vec!["/a:relative".into()],
                bind_ip: None,
                extra_ports: vec![],
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            DockerConfig {
                image: None,
                extra_mounts: vec![],
                bind_ip: Some("not-an-ip".into()),
                extra_ports: vec![],
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn palworld_config_validation() {
        let mut c = PalworldInstanceConfig::default();
        assert!(c.validate().is_ok());
        c.discord_webhook_url = Some("http://x".into());
        assert!(c.validate().is_err());
        c.discord_webhook_url = Some("https://discord.com/api/webhooks/x".into());
        assert!(c.validate().is_ok());
        c.steam_username = Some("user".into());
        assert!(c.validate().is_err());
        c.steam_password = Some("pass".into());
        assert!(c.validate().is_ok());
    }

    #[test]
    fn record_serde_roundtrip() {
        let record: InstanceRecord = serde_yaml::from_str(
            "id: pals\nname: Pals\nowner: o\ncreated_at: 'x'\nport: 8300\npalworld:\n  query_port: 27016\n  flags:\n    multithreading: false\n",
        )
        .unwrap();
        assert_eq!(record.port, 8300);
        assert_eq!(record.palworld.query_port, 27016);
        assert!(!record.palworld.flags.multithreading);
        assert!(record.palworld.enable_ue4ss);
        assert_eq!(record.palworld.ue4ss_version, "4.0.0");
        // Older/leaner records deserialize with defaults.
        let minimal: InstanceRecord =
            serde_yaml::from_str("id: a\nname: A\nowner: o\ncreated_at: 'x'\n").unwrap();
        assert_eq!(minimal.port, 8211);
        let text = serde_yaml::to_string(&minimal).unwrap();
        let again: InstanceRecord = serde_yaml::from_str(&text).unwrap();
        assert_eq!(again, minimal);
    }

    #[test]
    fn extra_ports_roundtrip_and_claim_host_ports() {
        let record: InstanceRecord = serde_yaml::from_str(
            "id: e\nname: E\nowner: o\ncreated_at: ''\nport: 15919\npalworld:\n  query_port: 15920\ndocker:\n  extra_ports:\n    - { host: 17992, container: 17992, proto: tcp }\n    - { host: 17993 }\n    - { host: 17994, container: 17993, proto: tcp }\n",
        )
        .unwrap();
        let ports = &record.docker.as_ref().unwrap().extra_ports;
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[1].spec(), "17993:17993/tcp");
        assert_eq!(ports[2].spec(), "17994:17993/tcp");
        assert_eq!(
            record.host_ports(),
            vec![
                (15919, PortProto::Udp),
                (15920, PortProto::Udp),
                (17992, PortProto::Tcp),
                (17993, PortProto::Tcp),
                (17994, PortProto::Tcp),
            ]
        );
        assert!(record.validate_ports().is_ok());
        let text = serde_yaml::to_string(&record).unwrap();
        let again: InstanceRecord = serde_yaml::from_str(&text).unwrap();
        assert_eq!(again, record);
        // A UDP extra on the instance's own game port is refused; TCP on the
        // same number is a different port.
        let mut clash = record.clone();
        clash.docker.as_mut().unwrap().extra_ports = vec![PortPublish {
            host: 15919,
            container: 25575,
            proto: PortProto::Udp,
        }];
        assert!(clash.validate_ports().is_err());
        clash.docker.as_mut().unwrap().extra_ports[0].proto = PortProto::Tcp;
        assert!(clash.validate_ports().is_ok());
    }

    #[test]
    fn exposure_decides_what_is_published() {
        let mut record: InstanceRecord =
            serde_yaml::from_str("id: x\nname: X\nowner: o\ncreated_at: ''\nport: 8211\n").unwrap();
        // No docker section: game + query public on every interface, REST
        // and RCON stay inside the container.
        let specs = |r: &InstanceRecord| -> Vec<String> {
            r.publishes().iter().map(|p| p.spec(8212)).collect()
        };
        assert_eq!(specs(&record), ["8211:8211/udp", "27015:27015/udp"]);
        // An old record's docker section (no exposure keys) keeps the game
        // ports public.
        let old: DockerConfig = serde_yaml::from_str("bind_ip: 100.64.0.5\n").unwrap();
        assert_eq!(old.game_expose, Exposure::Public);
        assert_eq!(old.rest.expose, Exposure::Internal);
        record.docker = Some(old);
        assert_eq!(
            specs(&record),
            ["100.64.0.5:8211:8211/udp", "100.64.0.5:27015:27015/udp"]
        );
        // REST on this host only, RCON public on the bind IP, query hidden.
        let docker = record.docker.as_mut().unwrap();
        docker.rest = ServicePort {
            expose: Exposure::Local,
            host_port: 18212,
        };
        docker.rcon = ServicePort {
            expose: Exposure::Public,
            host_port: 25575,
        };
        docker.query_expose = Exposure::Internal;
        assert!(docker.validate().is_ok());
        let published = record.publishes();
        assert_eq!(
            published.iter().map(|p| p.spec(9999)).collect::<Vec<_>>(),
            [
                "100.64.0.5:8211:8211/udp",
                "127.0.0.1:18212:9999/tcp",
                "100.64.0.5:25575:9999/tcp"
            ]
        );
        assert_eq!(record.docker_config().exposed_services().len(), 2);
        // IPv6 bind addresses are bracketed for docker -p.
        record.docker.as_mut().unwrap().bind_ip = Some("fd7a::5".into());
        assert_eq!(record.publishes()[0].spec(0), "[fd7a::5]:8211:8211/udp");
        // Exposed without a host port is refused.
        let mut bad = record.docker_config();
        bad.rest.host_port = 0;
        assert!(bad.validate().is_err());
        // Internal needs no host port.
        bad.rest.expose = Exposure::Internal;
        assert!(bad.validate().is_ok());
    }

    #[test]
    fn one_instance_cannot_publish_a_host_port_twice() {
        let mut record: InstanceRecord =
            serde_yaml::from_str("id: x\nname: X\nowner: o\ncreated_at: ''\nport: 8211\n").unwrap();
        assert!(record.validate_ports().is_ok());
        let docker = DockerConfig {
            rest: ServicePort {
                expose: Exposure::Public,
                host_port: 25575,
            },
            rcon: ServicePort {
                expose: Exposure::Local,
                host_port: 25575,
            },
            ..Default::default()
        };
        record.docker = Some(docker);
        let err = record.validate_ports().unwrap_err().to_string();
        assert!(err.contains("REST API") && err.contains("RCON"), "{err}");
        // Game and query on the same number collide even when unpublished.
        let mut same: InstanceRecord = serde_yaml::from_str(
            "id: x\nname: X\nowner: o\ncreated_at: ''\nport: 9000\npalworld:\n  query_port: 9000\n",
        )
        .unwrap();
        same.docker = Some(DockerConfig {
            game_expose: Exposure::Internal,
            query_expose: Exposure::Internal,
            ..Default::default()
        });
        assert!(same.validate_ports().is_err());
    }

    #[test]
    fn legacy_access_levels_migrate_to_roles() {
        let legacy: InstanceRecord = serde_yaml::from_str(
            "id: x\nname: X\nowner: me\ncreated_at: ''\naccess:\n  - user: friend\n    level: manage\n  - user: dad\n    level: view\n",
        )
        .unwrap();
        assert!(legacy.access.iter().any(|a| a.level.is_some()));
        let record = legacy.normalized();
        assert!(record.access.iter().all(|a| a.level.is_none()));
        assert_eq!(
            record.access_entry("friend").unwrap().roles,
            vec!["instance-manager".to_string()]
        );
        assert_eq!(
            record.access_entry("dad").unwrap().roles,
            vec!["viewer".to_string()]
        );
    }
}
