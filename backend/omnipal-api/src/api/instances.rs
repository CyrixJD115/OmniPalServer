//! Instance CRUD handlers: create, update, resource quotas, Docker options,
//! and per-instance usage summaries.
use crate::auth::{INSTANCE_PERMISSIONS, User};
use omnipal_core::error::{ApiError, Result};
use omnipal_server::instances::{
    AccessEntry, DockerConfig, Exposure, Instance, InstanceRecord, PalworldInstanceConfig,
    PortProto, PortPublish, ResourcePolicy, SERVICE_RCON, SERVICE_REST, ServicePort,
};
use serde_json::{Value, json};
use std::sync::Arc;

use super::helpers::value_string;
use super::state::AppState;

pub(super) fn usage_json(metrics: &Value) -> Value {
    json!({
        "cpu_percent": metrics["cpu_percent"].as_f64().unwrap_or(0.0),
        "memory_mb": metrics["memory_mb"].as_f64().unwrap_or(0.0),
        "disk_mb": metrics["disk_mb"].as_f64().unwrap_or(0.0),
        "fps": metrics["fps"].as_f64(),
        "players": metrics["players"].as_u64(),
        "usage_source": metrics["usage_source"].as_str().unwrap_or("unknown"),
    })
}

/// Aligned plain-text table for `GET /instances?format=text`.
pub(super) fn instances_text(list: &[Value]) -> String {
    const HEADERS: [&str; 7] = [
        "ID",
        "NAME",
        "STATUS",
        "GAME PORT",
        "QUERY PORT",
        "PLAYERS",
        "OWNER",
    ];
    let rows: Vec<[String; 7]> = list
        .iter()
        .map(|i| {
            [
                i["id"].as_str().unwrap_or_default().to_owned(),
                i["name"].as_str().unwrap_or_default().to_owned(),
                i["status"].as_str().unwrap_or_default().to_owned(),
                i["port"].as_u64().map_or(String::new(), |p| p.to_string()),
                i["query_port"]
                    .as_u64()
                    .map_or(String::new(), |p| p.to_string()),
                i["usage"]["players"]
                    .as_u64()
                    .map_or("-".into(), |p| p.to_string()),
                i["owner"].as_str().unwrap_or_default().to_owned(),
            ]
        })
        .collect();
    let widths: Vec<usize> = (0..7)
        .map(|col| {
            rows.iter()
                .map(|row| row[col].chars().count())
                .chain(std::iter::once(HEADERS[col].len()))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: &[String; 7]| {
        cells
            .iter()
            .enumerate()
            .map(|(col, cell)| format!("{cell:<width$}", width = widths[col]))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_owned()
    };
    let header_row: [String; 7] = HEADERS.map(str::to_owned);
    let mut body = String::new();
    body.push_str(&line(&header_row));
    body.push('\n');
    body.push_str(&"-".repeat(line(&header_row).chars().count()));
    body.push('\n');
    for row in &rows {
        body.push_str(&line(row));
        body.push('\n');
    }
    body
}

const INFRA_DENIED: &str = "CPU, memory and Docker settings can only be changed by a panel owner \
     (or a role holding the global INSTANCES_LIMITS permission)";

const INFRA_KEYS: [&str; 3] = ["memory_mb", "cpus", "docker"];

/// Whether an UPDATE body changes host-level infrastructure (resource limits
/// or any Docker option). Presence counts: an explicit null clears a limit.
fn touches_infrastructure(b: &Value) -> bool {
    INFRA_KEYS.iter().any(|k| b.get(*k).is_some())
}

/// Whether a CREATE body asks for infrastructure. Null means "nothing
/// requested" there, so a client that always sends the keys still works.
fn requests_infrastructure(b: &Value) -> bool {
    INFRA_KEYS
        .iter()
        .any(|k| b.get(*k).is_some_and(|v| !v.is_null()))
}

/// What the requesting account may do with one instance, for the UI. The
/// API re-checks every one of these on the actual request.
pub(super) async fn capabilities(s: &AppState, u: &User, record: &InstanceRecord) -> Value {
    let held = s.auth.instance_permissions(u, record).await;
    let holds = |p: &str| held.iter().any(|h| h == p);
    let owner = s.auth.is_owner(u).await;
    let infra = s.auth.can_manage_infrastructure(u).await;
    let mine = record.owner == u.username;
    json!({
        "control": holds("SERVER_MANAGE"),
        "configure": infra || holds("INSTANCES_CONFIGURE"),
        "resources": infra,
        "share": owner || mine || holds("INSTANCES_SHARE")
            || s.auth.require(u, "INSTANCES_SHARE").await.is_ok(),
        "delete": owner || mine || s.auth.require(u, "INSTANCES_DELETE").await.is_ok(),
    })
}

/// Apply a request body's `docker` object on top of the current options.
///
/// The body is a patch: a field it leaves out keeps its current value, an
/// explicit `null` (or an empty string) clears it, and `"docker": null`
/// drops the whole section. Replacing wholesale let any edit that carried a
/// partial `docker` object — or a stale form — silently reset the bind IP,
/// republishing the game ports on every interface.
fn merge_docker(
    v: &Value,
    current: Option<&DockerConfig>,
    ports: ContainerPorts,
) -> Result<DockerConfig> {
    let mut config = current.cloned().unwrap_or_default();
    fn text(x: &Value) -> Option<String> {
        x.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    }
    match v.get("image") {
        None => {}
        Some(Value::Null) => config.image = None,
        Some(x) => config.image = text(x),
    }
    match v.get("bind_ip") {
        None => {}
        Some(Value::Null) => config.bind_ip = None,
        Some(x) => config.bind_ip = text(x),
    }
    if let Some(ip) = &config.bind_ip
        && ip.parse::<std::net::IpAddr>().is_err()
    {
        return Err(ApiError::bad(
            "'docker.bind_ip' must be an IP address (e.g. 100.64.0.5 or 127.0.0.1)",
        ));
    }
    if let Some(a) = v.get("extra_mounts").and_then(Value::as_array) {
        config.extra_mounts = a.iter().filter_map(text).collect();
    }
    match v.get("extra_ports") {
        None => {}
        Some(Value::Null) => config.extra_ports.clear(),
        Some(Value::Array(items)) => {
            config.extra_ports = items
                .iter()
                .filter(|x| !x.as_str().is_some_and(|t| t.trim().is_empty()))
                .map(parse_port)
                .collect::<Result<_>>()?;
        }
        Some(_) => {
            return Err(ApiError::bad(
                "'docker.extra_ports' must be a list of \"host[:container][/tcp|udp]\" strings \
                 or {host, container, proto} objects",
            ));
        }
    }
    if let Some(x) = v.get("game_expose") {
        config.game_expose = parse_exposure(x, "docker.game_expose")?;
    }
    if let Some(x) = v.get("query_expose") {
        config.query_expose = parse_exposure(x, "docker.query_expose")?;
    }
    if let Some(x) = v.get("rest") {
        config.rest = merge_service(x, config.rest, "docker.rest", ports.rest)?;
    }
    if let Some(x) = v.get("rcon") {
        config.rcon = merge_service(x, config.rcon, "docker.rcon", ports.rcon)?;
    }
    Ok(config)
}

/// The REST API's and RCON's ports inside the container (from the
/// instance's PalWorldSettings.ini; the game defaults before it exists).
#[derive(Clone, Copy, Debug)]
pub(super) struct ContainerPorts {
    pub rest: u16,
    pub rcon: u16,
    pub rcon_enabled: bool,
}

impl Default for ContainerPorts {
    fn default() -> Self {
        Self {
            rest: 8212,
            rcon: 25575,
            rcon_enabled: false,
        }
    }
}

impl ContainerPorts {
    pub(super) fn of(instance: &Instance) -> Self {
        let doc = omnipal_server::palworld::settings::WorldSettings::parse(
            &std::fs::read_to_string(instance.paths.palworld_settings_path()).unwrap_or_default(),
        );
        Self {
            rest: doc.rest_api_port(),
            rcon: doc.rcon_port(),
            rcon_enabled: doc.rcon_enabled(),
        }
    }
}

/// `"internal"`, `"local"` or `"public"`.
fn parse_exposure(x: &Value, key: &str) -> Result<Exposure> {
    serde_json::from_value::<Exposure>(x.clone()).map_err(|_| {
        ApiError::bad(format!(
            "'{key}' must be \"internal\" (inside Docker only), \"local\" (this host only) \
             or \"public\""
        ))
    })
}

/// Patch one REST/RCON exposure: `{"expose": "local", "host_port": 18212}`
/// (either key optional) or just the exposure string. Exposing it without a
/// host port publishes it on the same number as inside the container.
fn merge_service(
    x: &Value,
    current: ServicePort,
    key: &str,
    container: u16,
) -> Result<ServicePort> {
    let mut next = current;
    match x {
        Value::String(_) => next.expose = parse_exposure(x, key)?,
        Value::Object(o) => {
            if let Some(e) = o.get("expose") {
                next.expose = parse_exposure(e, &format!("{key}.expose"))?;
            }
            match o.get("host_port") {
                None => {}
                Some(Value::Null) => next.host_port = 0,
                Some(p) => {
                    next.host_port =
                        p.as_u64()
                            .and_then(|p| u16::try_from(p).ok())
                            .ok_or_else(|| {
                                ApiError::bad(format!("'{key}.host_port' must be a port, 1..65535"))
                            })?;
                }
            }
        }
        _ => {
            return Err(ApiError::bad(format!(
                "'{key}' must be an exposure string or {{expose, host_port}}"
            )));
        }
    }
    if next.expose.is_published() && next.host_port == 0 {
        next.host_port = container;
    }
    Ok(next)
}

fn exposure_rank(e: Exposure) -> u8 {
    match e {
        Exposure::Internal => 0,
        Exposure::Local => 1,
        Exposure::Public => 2,
    }
}

/// The REST/RCON exposures `next` widens compared to `current` (more
/// reachable than before, or public on a different address), plus extra
/// ports that newly republish their container ports. Each needs the
/// operator's explicit acknowledgement.
fn widened_services(
    current: Option<&DockerConfig>,
    next: &DockerConfig,
    ports: ContainerPorts,
) -> Vec<&'static str> {
    let before = current.cloned().unwrap_or_default();
    let mut out = Vec::new();
    for (name, was, now) in [
        (SERVICE_REST, before.rest, next.rest),
        (SERVICE_RCON, before.rcon, next.rcon),
    ] {
        let wider = exposure_rank(now.expose) > exposure_rank(was.expose)
            || (now.expose == Exposure::Public && before.bind_ip != next.bind_ip);
        if wider {
            out.push(name);
        }
    }
    let republished = |config: &DockerConfig, port: u16| {
        config
            .extra_ports
            .iter()
            .any(|p| p.proto == PortProto::Tcp && p.container_port() == port)
    };
    for (name, port) in [(SERVICE_REST, ports.rest), (SERVICE_RCON, ports.rcon)] {
        if republished(next, port) && !republished(&before, port) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// The warning an operator must accept before exposing the REST API or
/// RCON outside the container.
pub(super) fn security_warning(services: &[&str]) -> String {
    let what = services.join(" and ");
    format!(
        "Security warning: the {what} gives full admin control of this server (kick, ban, \
         broadcast, save, shut it down{rcon}), and it is not encrypted: the admin password \
         crosses the network in the clear. Anyone who can reach the port can try to guess that \
         password. The panel itself never needs it exposed (it talks to the server through \
         Docker). If you go ahead: keep AdminPassword long and random, prefer \"This machine \
         only\" or a VPN/Tailscale bind address over Public, and switch it back to \"Inside \
         Docker only\" when you are done.",
        rcon = if services.contains(&SERVICE_RCON) {
            ", and run any admin command"
        } else {
            ""
        }
    )
}

/// The note every Public port gets: publishing opens the port on this host
/// only; the network in front of it decides whether the internet reaches it.
pub(super) fn port_forward_note(ports: &str) -> String {
    format!(
        "Public only opens {ports} on this host. For players or tools on the internet to reach \
         it, the router or firewall in front of this host must forward it here. If you do not \
         own or run this network (a hosting provider, school, workplace or shared network), ask \
         its system administrator to set up the port forward; if you do, add it in your router \
         yourself."
    )
}

/// What the instance's exposure means, for the create/update response:
/// security warnings for an exposed REST API/RCON and the port-forward note
/// for Public ports.
pub(super) fn exposure_notices(record: &InstanceRecord, ports: ContainerPorts) -> Vec<Value> {
    let docker = record.docker_config();
    let mut out = Vec::new();
    let exposed: Vec<&str> = docker
        .exposed_services()
        .iter()
        .map(|(n, _, _)| *n)
        .collect();
    if !exposed.is_empty() {
        out.push(json!({"level": "danger", "text": security_warning(&exposed)}));
    }
    if docker.rcon.expose.is_published() && !ports.rcon_enabled {
        out.push(json!({
            "level": "info",
            "text": "RCON is exposed but RCONEnabled is off in World Settings, so nothing answers on that port until you turn it on."
        }));
    }
    let public: Vec<String> = record
        .publishes()
        .iter()
        .filter(|p| p.label != "extra")
        .filter(|p| match p.label {
            "game" => docker.game_expose == Exposure::Public,
            "query" => docker.query_expose == Exposure::Public,
            SERVICE_REST => docker.rest.expose == Exposure::Public,
            _ => docker.rcon.expose == Exposure::Public,
        })
        .map(|p| format!("{} {}/{}", p.label, p.host, p.proto.as_str()))
        .collect();
    if !public.is_empty() {
        out.push(json!({"level": "info", "text": port_forward_note(&public.join(", "))}));
    }
    out
}

/// One `docker.extra_ports` entry: `"17994:17993/tcp"` or
/// `{"host": 17994, "container": 17993, "proto": "tcp"}`.
fn parse_port(x: &Value) -> Result<PortPublish> {
    match x {
        Value::String(t) => PortPublish::parse(t).map_err(|e| ApiError::bad(e.to_string())),
        Value::Object(_) => serde_json::from_value::<PortPublish>(x.clone()).map_err(|_| {
            ApiError::bad(
                "an extra port object needs a numeric 'host' and may carry 'container' and \
                 'proto' (tcp or udp)",
            )
        }),
        _ => Err(ApiError::bad("an extra port must be a string or an object")),
    }
}

/// The per-instance Docker options after a request body, with the
/// host-mount gate applied.
async fn docker_from_body(
    s: &AppState,
    b: &Value,
    current: Option<&DockerConfig>,
    ports: ContainerPorts,
) -> Result<Option<DockerConfig>> {
    let v = match b.get("docker") {
        // Absent keeps everything; an explicit null drops the section.
        None => return Ok(current.cloned()),
        Some(Value::Null) => return Ok(None),
        Some(v) => v,
    };
    let config = merge_docker(v, current, ports)?;
    // Exposing the REST API or RCON is an explicit, acknowledged choice:
    // the request must carry `acknowledge_exposure_risk: true` (top level
    // or inside `docker`) after showing the operator the warning.
    let widened = widened_services(current, &config, ports);
    let acknowledged = [
        b.get("acknowledge_exposure_risk"),
        v.get("acknowledge_exposure_risk"),
    ]
    .into_iter()
    .flatten()
    .any(|x| x.as_bool() == Some(true));
    if !widened.is_empty() && !acknowledged {
        return Err(ApiError::bad(format!(
            "{} To go ahead, resend the request with \"acknowledge_exposure_risk\": true.",
            security_warning(&widened)
        )));
    }
    if !config.extra_mounts.is_empty() && !s.config.docker_allow_host_mounts {
        return Err(ApiError::forbidden(
            "Docker bind mounts are disabled on this host; set \
             DOCKER_ALLOW_HOST_MOUNTS=true to allow them",
        ));
    }
    config
        .validate()
        .map_err(|e| ApiError::bad(e.to_string()))?;
    Ok(Some(config))
}

/// Build the Palworld config from a request body, keeping defaults for
/// anything absent. Credentials are only ever SET, never read back.
fn palworld_from_body(
    current: &PalworldInstanceConfig,
    b: &Value,
) -> Result<PalworldInstanceConfig> {
    let src = match b.get("palworld") {
        Some(v) if v.is_object() => v.clone(),
        _ => json!({}),
    };
    let mut next = current.clone();
    if let Some(tz) = src["timezone"].as_str() {
        let tz = tz.trim();
        if tz.is_empty()
            || tz.len() > 64
            || !tz
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
        {
            return Err(ApiError::bad(
                "timezone must be an IANA name like Europe/Berlin",
            ));
        }
        next.timezone = tz.to_owned();
    }
    if let Some(p) = src["query_port"].as_u64() {
        next.query_port =
            u16::try_from(p).map_err(|_| ApiError::bad("'query_port' must be a port"))?;
    }
    if let Some(f) = src.get("flags").filter(|f| f.is_object()) {
        let flags = &mut next.flags;
        if let Some(v) = f["multithreading"].as_bool() {
            flags.multithreading = v;
        }
        match f.get("worker_threads") {
            Some(Value::Null) => flags.worker_threads = None,
            Some(v) => {
                let n = v
                    .as_u64()
                    .or_else(|| v.as_str()?.parse().ok())
                    .ok_or_else(|| ApiError::bad("'worker_threads' must be an integer or null"))?;
                if !(1..=512).contains(&n) {
                    return Err(ApiError::bad("'worker_threads' must be 1..512"));
                }
                flags.worker_threads = Some(n as u32);
            }
            None => {}
        }
        if let Some(v) = f["community"].as_bool() {
            flags.community = v;
        }
        if let Some(v) = f["public_ip"].as_str() {
            let v = v.trim();
            if v.parse::<std::net::IpAddr>().is_err() {
                return Err(ApiError::bad("'public_ip' must be an IP address"));
            }
            flags.public_ip = Some(v.to_owned());
        }
        if let Some(v) = f["public_port"].as_u64() {
            flags.public_port =
                Some(u16::try_from(v).map_err(|_| ApiError::bad("'public_port' must be a port"))?);
        }
        if let Some(v) = f["extra_args"].as_array() {
            flags.extra_args = v
                .iter()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect();
        }
    }
    if let Some(v) = src["enable_ue4ss"].as_bool() {
        next.enable_ue4ss = v;
    }
    if let Some(v) = src["ue4ss_version"].as_str() {
        let v = v.trim();
        if v.is_empty() || !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') {
            return Err(ApiError::bad("'ue4ss_version' must look like 3.0.1"));
        }
        next.ue4ss_version = v.to_owned();
    }
    if let Some(v) = src["ue4ss_force_update"].as_bool() {
        next.ue4ss_force_update = v;
    }
    if let Some(v) = src["log_filter"].as_bool() {
        next.log_filter = v;
    }
    if let Some(v) = src["log_format"].as_str() {
        if !["default", "json", "logfmt", "colored", "plain"].contains(&v) {
            return Err(ApiError::bad(
                "'log_format' must be default, json, logfmt, colored, or plain",
            ));
        }
        next.log_format = v.to_owned();
    }
    if let Some(v) = src["discord_webhook_url"].as_str() {
        next.discord_webhook_url = (!v.trim().is_empty()).then(|| v.trim().to_owned());
    }
    // Steam login for game updates. Empty strings keep what is stored (the
    // password is never sent back to the UI); `steam_clear` removes both.
    if src["steam_clear"].as_bool() == Some(true) {
        next.steam_username = None;
        next.steam_password = None;
    }
    if let Some(v) = src["steam_username"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if v.len() > 64 || !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(ApiError::bad(
                "'steam_username' must be a Steam account name (letters, digits, _)",
            ));
        }
        next.steam_username = Some(v.to_owned());
    }
    if let Some(v) = src["steam_password"].as_str().filter(|s| !s.is_empty()) {
        if v.len() > 256 || v.contains(['\n', '\r', '\0']) {
            return Err(ApiError::bad(
                "'steam_password' must be one line of at most 256 characters",
            ));
        }
        next.steam_password = Some(v.to_owned());
    }
    next.validate().map_err(|e| ApiError::bad(e.to_string()))?;
    Ok(next)
}

/// Create an instance after checking quotas and port availability.
pub(super) async fn create_instance(s: &AppState, u: &User, b: &Value) -> Result<Value> {
    let name = value_string(b, "name")?.trim().to_owned();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(ApiError::bad("name must be 1..64 characters"));
    }
    omnipal_core::files::component(&name).map_err(|e| ApiError::bad(e.message))?;
    let infra = s.auth.can_manage_infrastructure(u).await;
    if !infra && requests_infrastructure(b) {
        return Err(ApiError::forbidden(INFRA_DENIED));
    }
    let requested = ResourcePolicy {
        memory_mb: b.get("memory_mb").and_then(Value::as_u64),
        cpus: b.get("cpus").and_then(Value::as_f64),
    };
    requested
        .validate()
        .map_err(|e| ApiError::bad(e.to_string()))?;
    let port = match b.get("port") {
        None | Some(Value::Null) => 0u16,
        Some(v) => v
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .ok_or_else(|| ApiError::bad("'port' must be a UDP port number (0 = auto)"))?,
    };
    let id = omnipal_server::instances::slug(&name);
    if omnipal_server::instances::valid_id(&id).is_err() {
        return Err(ApiError::bad(format!(
            "could not derive a valid instance id from '{name}'"
        )));
    }
    let mut palworld = palworld_from_body(&PalworldInstanceConfig::default(), b)?;
    // An absent query_port means "unset" (0): the manager derives it from the
    // game port. The struct's own default (27015) would otherwise masquerade
    // as an explicit request.
    if b.get("palworld")
        .map(|p| p.get("query_port").is_none())
        .unwrap_or(true)
    {
        palworld.query_port = 0;
    }
    let record = InstanceRecord {
        id,
        name,
        owner: u.username.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
        port,
        docker: if infra {
            docker_from_body(s, b, None, ContainerPorts::default()).await?
        } else {
            None
        },
        resources: requested,
        palworld,
        access: vec![],
        autostart: b["autostart"].as_bool().unwrap_or(false),
    };
    let quotas = u.quotas.clone();
    let is_owner_role = s.auth.is_owner(u).await;
    let username = u.username.clone();
    let instance = s
        .instances
        .create(record, move |records, record| {
            if is_owner_role {
                return Ok(());
            }
            let owned: Vec<&InstanceRecord> =
                records.iter().filter(|r| r.owner == username).collect();
            if !infra {
                // The creator cannot pick limits: an account with quotas
                // gets its fair share of what is left, decided here under
                // the registry lock, and the owner can retune it later.
                record.resources = quotas.default_share(&owned)?;
            }
            quotas.check(&owned, record.resources)
        })
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    let mut item = instance.summary();
    item["usage"] = usage_json(&Value::Null);
    item["capabilities"] = capabilities(s, u, &instance.record()).await;
    item["notices"] = json!(exposure_notices(
        &instance.record(),
        ContainerPorts::of(&instance)
    ));
    Ok(item)
}

/// Update an instance's editable fields. Container, ports, and Palworld
/// changes require the instance to be stopped (enforced by the manager).
pub(super) async fn update_instance(
    s: &AppState,
    u: &User,
    instance: &Arc<Instance>,
    b: &Value,
) -> Result<Value> {
    let record = instance.record();
    let actor_is_owner = s.auth.is_owner(u).await;
    let is_instance_owner = record.owner == u.username;
    let infra = s.auth.can_manage_infrastructure(u).await;
    let held = s.auth.instance_permissions(u, &record).await;
    let holds = |p: &str| held.iter().any(|h| h == p);
    let can_configure = infra || holds("INSTANCES_CONFIGURE");
    let can_share = actor_is_owner
        || is_instance_owner
        || holds("INSTANCES_SHARE")
        || s.auth.require(u, "INSTANCES_SHARE").await.is_ok();
    let touches_config = ["name", "port", "palworld", "autostart"]
        .iter()
        .any(|k| b.get(*k).is_some());
    if touches_infrastructure(b) && !infra {
        return Err(ApiError::forbidden(INFRA_DENIED));
    }
    if touches_config && !can_configure {
        return Err(ApiError::forbidden(
            "Changing this instance's name, ports or launch options needs INSTANCES_CONFIGURE on it",
        ));
    }
    if b.get("access").is_some() && !can_share {
        return Err(ApiError::forbidden(
            "Only the instance owner, a panel owner, or a holder of INSTANCES_SHARE may manage instance access",
        ));
    }
    if !touches_config && !touches_infrastructure(b) && b.get("access").is_none() {
        return Err(ApiError::bad("Nothing to update"));
    }
    let resources_changed = b.get("memory_mb").is_some() || b.get("cpus").is_some();
    let mut next = record.clone();
    if let Some(name) = b["name"].as_str() {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err(ApiError::bad("name must be 1..64 characters"));
        }
        omnipal_core::files::component(name).map_err(|e| ApiError::bad(e.message))?;
        next.name = name.into();
    }
    if let Some(port) = b["port"].as_u64() {
        let port =
            u16::try_from(port).map_err(|_| ApiError::bad("'port' must be a UDP port number"))?;
        next.port = port;
    }
    if b.get("docker").is_some() {
        let docker =
            docker_from_body(s, b, next.docker.as_ref(), ContainerPorts::of(instance)).await?;
        next.docker = docker;
    }
    if b.get("palworld").is_some() {
        next.palworld = palworld_from_body(&next.palworld, b)?;
    }
    if let Some(autostart) = b["autostart"].as_bool() {
        next.autostart = autostart;
    }
    if let Some(v) = b.get("memory_mb") {
        next.resources.memory_mb = match v {
            Value::Null => None,
            v => Some(v.as_u64().ok_or_else(|| {
                ApiError::bad("'memory_mb' must be a whole number of MiB or null")
            })?),
        };
    }
    if let Some(v) = b.get("cpus") {
        next.resources.cpus = match v {
            Value::Null => None,
            v => Some(
                v.as_f64()
                    .ok_or_else(|| ApiError::bad("'cpus' must be a number or null"))?,
            ),
        };
    }
    if let Some(access) = b.get("access") {
        let access = access
            .as_array()
            .ok_or_else(|| ApiError::bad("'access' must be a list"))?;
        let mut entries: Vec<AccessEntry> = Vec::new();
        for entry in access {
            let user = entry["user"]
                .as_str()
                .ok_or_else(|| ApiError::bad("access entries need a user"))?;
            omnipal_core::files::component(user).map_err(|e| ApiError::bad(e.message))?;
            if user == record.owner {
                return Err(ApiError::bad(format!(
                    "{user} owns this instance; owners need no access entry"
                )));
            }
            if entries.iter().any(|e| e.user == user) {
                return Err(ApiError::bad(format!("{user} is listed twice")));
            }
            if !s.auth.user_exists(user).await {
                return Err(ApiError::bad(format!("Unknown user: {user}")));
            }
            let mut roles: Vec<String> = match entry.get("roles") {
                Some(Value::Array(arr)) => arr
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(String::from)
                            .ok_or_else(|| ApiError::bad("access roles must be role names"))
                    })
                    .collect::<Result<_>>()?,
                Some(Value::String(role)) => vec![role.clone()],
                _ => match entry["level"].as_str().unwrap_or("view") {
                    "manage" => vec!["instance-manager".into()],
                    _ => vec!["viewer".into()],
                },
            };
            roles.sort();
            roles.dedup();
            if roles.is_empty() {
                continue;
            }
            // An unknown name would sit dormant and silently grant whatever
            // a role created later under that name carries.
            if let Some(unknown) = s.auth.unknown_role(&roles).await {
                return Err(ApiError::bad(format!("Unknown role: {unknown}")));
            }
            entries.push(AccessEntry {
                user: user.into(),
                roles,
                level: None,
            });
        }
        // Delegation guard for sharers who are neither the panel owner nor
        // the instance's owner: every entry they add, change or REMOVE must
        // carry only instance capabilities they hold here themselves, so a
        // limited co-operator can neither escalate a friend nor strip a
        // stronger co-operator.
        if !actor_is_owner && !is_instance_owner {
            let old = &record.access;
            let mut touched: Vec<&AccessEntry> = Vec::new();
            for e in &entries {
                if old.iter().find(|o| o.user == e.user).map(|o| &o.roles) != Some(&e.roles) {
                    touched.push(e);
                }
            }
            for o in old {
                match entries.iter().find(|e| e.user == o.user) {
                    Some(e) if e.roles == o.roles => {}
                    _ => touched.push(o),
                }
            }
            for e in touched {
                let granted = s.auth.role_permissions(&e.roles).await;
                if let Some(missing) = granted
                    .iter()
                    .filter(|p| INSTANCE_PERMISSIONS.contains(&p.as_str()))
                    .find(|p| !held.contains(p))
                {
                    return Err(ApiError::forbidden(format!(
                        "You cannot change {user}'s access — it carries {missing}, which you do not hold on this instance",
                        user = e.user
                    )));
                }
            }
        }
        next.access = entries;
    }
    next.resources
        .validate()
        .map_err(|e| ApiError::bad(e.to_string()))?;
    let quotas = s.auth.user_quotas(&next.owner).await.unwrap_or_default();
    let skip_quota = actor_is_owner || !resources_changed;
    let owner = next.owner.clone();
    let target_id = next.id.clone();
    s.instances
        .configure(&record.id, next, move |records| {
            if skip_quota {
                return Ok(());
            }
            let owned: Vec<&InstanceRecord> = records.iter().filter(|r| r.owner == owner).collect();
            quotas.check_totals(&owned)
        })
        .await
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let instance = s
        .instances
        .get(&target_id)
        .await
        .ok_or_else(|| ApiError::missing("Instance vanished"))?;
    let mut item = instance.summary();
    item["usage"] = usage_json(&s.instance_metrics(&target_id));
    item["capabilities"] = capabilities(s, u, &instance.record()).await;
    item["notices"] = json!(exposure_notices(
        &instance.record(),
        ContainerPorts::of(&instance)
    ));
    Ok(item)
}

#[cfg(test)]
mod docker_merge_tests {
    use super::merge_docker;
    use super::{ContainerPorts, DockerConfig, PortPublish};
    use serde_json::json;

    fn pinned() -> DockerConfig {
        DockerConfig {
            image: Some("omnipal-palworld:custom".into()),
            extra_mounts: vec!["/a:/a".into()],
            bind_ip: Some("100.74.133.65".into()),
            extra_ports: vec![PortPublish::parse("17993").unwrap()],
            ..Default::default()
        }
    }

    #[test]
    fn extra_ports_accept_strings_and_objects() {
        let next = merge_docker(
            &json!({"extra_ports": ["17992", {"host": 17994, "container": 17993, "proto": "tcp"}, ""]}),
            Some(&pinned()),
            ContainerPorts::default(),
        )
        .unwrap();
        let specs: Vec<String> = next.extra_ports.iter().map(|p| p.spec()).collect();
        assert_eq!(specs, ["17992:17992/tcp", "17994:17993/tcp"]);
        // Absent keeps, null and [] clear, junk is refused.
        assert_eq!(
            merge_docker(&json!({}), Some(&pinned()), ContainerPorts::default())
                .unwrap()
                .extra_ports
                .len(),
            1
        );
        assert!(
            merge_docker(
                &json!({"extra_ports": null}),
                Some(&pinned()),
                ContainerPorts::default()
            )
            .unwrap()
            .extra_ports
            .is_empty()
        );
        assert!(
            merge_docker(
                &json!({"extra_ports": []}),
                Some(&pinned()),
                ContainerPorts::default()
            )
            .unwrap()
            .extra_ports
            .is_empty()
        );
        assert!(
            merge_docker(
                &json!({"extra_ports": "17993"}),
                None,
                ContainerPorts::default()
            )
            .is_err()
        );
        assert!(
            merge_docker(
                &json!({"extra_ports": ["17993/sctp"]}),
                None,
                ContainerPorts::default()
            )
            .is_err()
        );
        assert!(
            merge_docker(
                &json!({"extra_ports": [{"host": "x"}]}),
                None,
                ContainerPorts::default()
            )
            .is_err()
        );
    }

    #[test]
    fn fields_absent_from_the_body_keep_their_value() {
        // An edit that only changes the image must not republish the ports.
        let next = merge_docker(
            &json!({"image": "other:1"}),
            Some(&pinned()),
            ContainerPorts::default(),
        )
        .unwrap();
        assert_eq!(next.bind_ip.as_deref(), Some("100.74.133.65"));
        assert_eq!(next.image.as_deref(), Some("other:1"));
        assert_eq!(next.extra_mounts, vec!["/a:/a".to_string()]);
        // An empty object changes nothing at all.
        assert_eq!(
            merge_docker(&json!({}), Some(&pinned()), ContainerPorts::default()).unwrap(),
            pinned()
        );
    }

    #[test]
    fn explicit_null_or_empty_clears_a_field() {
        let next = merge_docker(
            &json!({"bind_ip": null}),
            Some(&pinned()),
            ContainerPorts::default(),
        )
        .unwrap();
        assert_eq!(next.bind_ip, None);
        assert_eq!(
            next.image.as_deref(),
            Some("omnipal-palworld:custom"),
            "only the cleared field changes"
        );
        let next = merge_docker(
            &json!({"bind_ip": "   "}),
            Some(&pinned()),
            ContainerPorts::default(),
        )
        .unwrap();
        assert_eq!(next.bind_ip, None);
        let next = merge_docker(
            &json!({"extra_mounts": []}),
            Some(&pinned()),
            ContainerPorts::default(),
        )
        .unwrap();
        assert!(next.extra_mounts.is_empty());
    }

    #[test]
    fn values_are_trimmed_and_validated() {
        let next = merge_docker(
            &json!({"bind_ip": " 127.0.0.1 "}),
            None,
            ContainerPorts::default(),
        )
        .unwrap();
        assert_eq!(next.bind_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(next.image, None, "nothing to inherit on create");
        assert!(
            merge_docker(
                &json!({"bind_ip": "not-an-ip"}),
                None,
                ContainerPorts::default()
            )
            .is_err()
        );
    }

    #[test]
    fn exposure_patches_and_defaults_the_host_port() {
        use super::{Exposure, merge_docker};
        let ports = ContainerPorts {
            rest: 8300,
            rcon: 25600,
            rcon_enabled: true,
        };
        // Exposing without a host port publishes on the container's number.
        let next = merge_docker(&json!({"rest": "local"}), Some(&pinned()), ports).unwrap();
        assert_eq!(next.rest.expose, Exposure::Local);
        assert_eq!(next.rest.host_port, 8300);
        // A chosen host port is kept; other fields survive the patch.
        let next = merge_docker(
            &json!({"rcon": {"expose": "public", "host_port": 26000}, "query_expose": "internal"}),
            Some(&next),
            ports,
        )
        .unwrap();
        assert_eq!(next.rcon.host_port, 26000);
        assert_eq!(next.rest.expose, Exposure::Local);
        assert_eq!(next.query_expose, Exposure::Internal);
        assert_eq!(next.bind_ip.as_deref(), Some("100.74.133.65"));
        assert!(merge_docker(&json!({"rest": "everywhere"}), None, ports).is_err());
        assert!(merge_docker(&json!({"rest": {"host_port": 70000}}), None, ports).is_err());
    }

    #[test]
    fn widening_rest_or_rcon_needs_acknowledgement() {
        use super::{merge_docker, widened_services};
        let ports = ContainerPorts::default();
        let base = pinned();
        let local = merge_docker(&json!({"rest": "local"}), Some(&base), ports).unwrap();
        assert_eq!(widened_services(Some(&base), &local, ports), ["REST API"]);
        // Narrowing or keeping is not widening.
        assert!(widened_services(Some(&local), &local, ports).is_empty());
        assert!(widened_services(Some(&local), &base, ports).is_empty());
        // Public on a new bind address is widening again.
        let public = merge_docker(&json!({"rest": "public"}), Some(&local), ports).unwrap();
        assert_eq!(widened_services(Some(&local), &public, ports), ["REST API"]);
        let moved = merge_docker(&json!({"bind_ip": null}), Some(&public), ports).unwrap();
        assert_eq!(widened_services(Some(&public), &moved, ports), ["REST API"]);
        // Republishing RCON's container port as an extra port counts too.
        let sneaky = merge_docker(
            &json!({"extra_ports": ["17993", "30000:25575"]}),
            Some(&base),
            ports,
        )
        .unwrap();
        assert_eq!(widened_services(Some(&base), &sneaky, ports), ["RCON"]);
        let text = super::security_warning(&["REST API", "RCON"]);
        assert!(text.contains("REST API and RCON") && text.contains("run any admin command"));
        assert!(super::port_forward_note("game 8211/udp").contains("system administrator"));
    }
}
