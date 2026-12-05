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
        let memory = sum_memory(owned.iter().map(|r| r.resources.memory_mb).chain([extra.memory_mb]));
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
        let slots = self
            .max_instances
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

/// Per-instance Docker options. Optional: every field falls back to the
/// panel-level defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Publish the game/query ports on this IP only (e.g. a tailscale
    /// address or 127.0.0.1). Empty/None publishes on every interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind_ip: Option<String>,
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
        Ok(())
    }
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
        };
        assert!(ok.validate().is_ok());
        assert!(DockerConfig::default().validate().is_ok());
        assert!(
            DockerConfig {
                image: Some("two words".into()),
                extra_mounts: vec![],
                bind_ip: None
            }
            .validate()
            .is_err()
        );
        assert!(
            DockerConfig {
                image: None,
                extra_mounts: vec!["/a:relative".into()],
                bind_ip: None
            }
            .validate()
            .is_err()
        );
        assert!(
            DockerConfig {
                image: None,
                extra_mounts: vec![],
                bind_ip: Some("not-an-ip".into())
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
