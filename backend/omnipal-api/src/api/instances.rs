//! Instance CRUD handlers: create, update, resource quotas, Docker options,
//! and per-instance usage summaries.
use crate::auth::{INSTANCE_PERMISSIONS, User};
use omnipal_core::error::{ApiError, Result};
use omnipal_server::instances::{
    AccessEntry, DockerConfig, Instance, InstanceRecord, PalworldInstanceConfig, ResourcePolicy,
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

/// The optional per-instance Docker options from a request body.
async fn docker_from_body(s: &AppState, b: &Value) -> Result<Option<DockerConfig>> {
    match b.get("docker") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let bind_ip = v["bind_ip"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(ip) = &bind_ip
                && ip.parse::<std::net::IpAddr>().is_err()
            {
                return Err(ApiError::bad(
                    "'docker.bind_ip' must be an IP address (e.g. 100.64.0.5 or 127.0.0.1)",
                ));
            }
            let config = DockerConfig {
                image: v["image"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from),
                extra_mounts: v["extra_mounts"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|m| m.as_str().map(str::trim))
                            .filter(|m| !m.is_empty())
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default(),
                bind_ip,
            };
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
    }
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
    if let Some(v) = src["steam_username"].as_str().filter(|s| !s.is_empty()) {
        next.steam_username = Some(v.to_owned());
    }
    if let Some(v) = src["steam_password"].as_str().filter(|s| !s.is_empty()) {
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
    let resources = ResourcePolicy {
        memory_mb: b.get("memory_mb").and_then(Value::as_u64),
        cpus: b.get("cpus").and_then(Value::as_f64),
    };
    resources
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
        docker: docker_from_body(s, b).await?,
        resources,
        palworld,
        access: vec![],
        autostart: b["autostart"].as_bool().unwrap_or(false),
    };
    let quotas = u.quotas.clone();
    let is_owner_role = s.auth.is_owner(u).await;
    let username = u.username.clone();
    let extra = record.resources;
    let instance = s
        .instances
        .create(record, move |records| {
            if is_owner_role {
                return Ok(());
            }
            let owned: Vec<&InstanceRecord> =
                records.iter().filter(|r| r.owner == username).collect();
            quotas.check(&owned, extra)
        })
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    let mut item = instance.summary();
    item["usage"] = usage_json(&Value::Null);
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
    let can_edit_limits = actor_is_owner
        || is_instance_owner
        || s.auth.require(u, "INSTANCES_LIMITS").await.is_ok()
        || s.auth
            .instance_permissions(u, &record)
            .await
            .iter()
            .any(|p| p == "INSTANCES_LIMITS");
    let can_edit_access = can_edit_limits || s.auth.require(u, "INSTANCES_SHARE").await.is_ok();
    let touches_limits = [
        "name",
        "port",
        "docker",
        "palworld",
        "memory_mb",
        "cpus",
        "autostart",
    ]
    .iter()
    .any(|k| b.get(*k).is_some());
    if b.get("access").is_some() && !can_edit_access {
        return Err(ApiError::forbidden(
            "Only the instance owner, a panel owner, or a holder of INSTANCES_SHARE may manage instance access",
        ));
    }
    if touches_limits && !can_edit_limits {
        return Err(ApiError::forbidden(
            "Only the instance owner, a panel owner, or a holder of INSTANCES_LIMITS may change its resources",
        ));
    }
    if !touches_limits && b.get("access").is_none() {
        return Err(ApiError::bad("Nothing to update"));
    }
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
        next.docker = docker_from_body(s, b).await?;
    }
    if b.get("palworld").is_some() {
        next.palworld = palworld_from_body(&next.palworld, b)?;
    }
    if let Some(autostart) = b["autostart"].as_bool() {
        next.autostart = autostart;
    }
    if b.get("memory_mb").is_some() {
        next.resources.memory_mb = b["memory_mb"].as_u64();
    }
    if b.get("cpus").is_some() {
        next.resources.cpus = b["cpus"].as_f64();
    }
    if let Some(access) = b["access"].as_array() {
        let mut entries = Vec::new();
        for entry in access {
            let user = entry["user"]
                .as_str()
                .ok_or_else(|| ApiError::bad("access entries need a user"))?;
            omnipal_core::files::component(user).map_err(|e| ApiError::bad(e.message))?;
            let mut roles: Vec<String> = match entry.get("roles") {
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect(),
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
            if !actor_is_owner {
                let granted: Vec<String> = s
                    .auth
                    .roles()
                    .await
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter(|r| roles.contains(&r["name"].as_str().unwrap_or_default().to_string()))
                    .flat_map(|r| r["permissions"].as_array().cloned().unwrap_or_default())
                    .filter_map(|p| p.as_str().map(str::to_string))
                    .filter(|p| INSTANCE_PERMISSIONS.contains(&p.as_str()))
                    .collect();
                let held = s.auth.instance_permissions(u, &record).await;
                if let Some(missing) = granted.iter().find(|p| !held.contains(p)) {
                    return Err(ApiError::forbidden(format!(
                        "You cannot grant {missing} on this instance — you do not hold it yourself"
                    )));
                }
            }
            entries.push(AccessEntry {
                user: user.into(),
                roles,
                level: None,
            });
        }
        next.access = entries;
    }
    next.resources
        .validate()
        .map_err(|e| ApiError::bad(e.to_string()))?;
    let quotas = s.auth.user_quotas(&next.owner).await.unwrap_or_default();
    let is_panel_owner = actor_is_owner;
    let owner = next.owner.clone();
    let target_id = next.id.clone();
    s.instances
        .configure(&record.id, next, move |records| {
            if is_panel_owner {
                return Ok(());
            }
            let memory: u64 = records
                .iter()
                .filter(|r| r.owner == owner)
                .map(|r| r.resources.memory_mb.unwrap_or(0))
                .sum();
            let cpus: f64 = records
                .iter()
                .filter(|r| r.owner == owner)
                .map(|r| r.resources.cpus.unwrap_or(0.0))
                .sum();
            if let Some(limit) = quotas.memory_mb
                && memory > limit
            {
                return Err(anyhow::anyhow!(format!(
                    "memory quota exceeded: {memory} MiB allocated > {limit} MiB"
                )));
            }
            if let Some(limit) = quotas.cpus
                && cpus > limit + 1e-9
            {
                return Err(anyhow::anyhow!(format!(
                    "cpu quota exceeded: {cpus:.2} allocated > {limit:.2}"
                )));
            }
            Ok(())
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
    Ok(item)
}
