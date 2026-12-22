//! PalDefender endpoints. Every one of them is inert unless the mod is
//! installed in the instance's `Win64` (`PalDefender.dll`): the rest of the
//! panel never has to know whether a server runs the anti-cheat or not.
//!
//! What lives here:
//! - `GET /paldefender` — whether the mod is installed and loadable
//! - REST API manager: `RESTConfig.json` (`enabled`, `port`), token
//!   create/list/revoke, and a connection test that names the real problem
//!   (disabled, nothing on the port, token not loaded, missing permission)
//!   instead of PalDefender's blanket 404
//! - `GET|POST /server/rest/pdapi/{route}` — the proxy. Each route maps to a
//!   panel permission AND the token permission the mod demands, so a shared
//!   instance cannot do more through the panel than the panel allows
//! - `Config.json` editor (type-checked patches) and the ban list
//! - Pal templates / summons / import rules
//! - RCON command runner for the mod's chat commands
//!
//! Paths and formats follow the mod's wiki; only `Enabled` is documented for
//! `RESTConfig.json`, so `Port` and everything else it writes are carried
//! through untouched (see `palworld::paldefender`).

use axum::http::{Method, StatusCode};
use omnipal_core::error::{ApiError, Result};
use omnipal_core::files::atomic_write_shared;
use omnipal_server::{
    instances::Instance,
    palworld::{
        paldefender::{PANEL_TOKEN, PalDefender, PalsKind, route_gate, token_allows},
        settings::WorldSettings,
    },
    server::Status,
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

use super::helpers::{data_response, optional_string, success, value_string};
use super::pd_commands;
use super::rest::rest_unavailable;
use super::state::AppState;
use crate::auth::User;

fn paldefender(svc: &Instance) -> PalDefender {
    PalDefender::new(&svc.paths.win64)
}

/// The gate every PalDefender handler passes through.
fn require_installed(svc: &Instance) -> Result<PalDefender> {
    let pd = paldefender(svc);
    if !pd.installed() {
        return Err(ApiError::missing(
            "PalDefender is not installed on this instance \
             (no PalDefender.dll in Pal/Binaries/Win64)",
        ));
    }
    Ok(pd)
}

/// The token the panel presents for a route: its own when that covers the
/// route, otherwise the first token that does. The mod reads tokens at boot
/// only, so a freshly created one is not usable until the server reloaded.
fn token_for(pd: &PalDefender, required: &str) -> Option<(String, String)> {
    let tokens = pd.list_tokens();
    let usable = |t: &omnipal_server::palworld::paldefender::RestToken| {
        !t.example
            && t.token.as_deref().is_some_and(|secret| !secret.is_empty())
            && token_allows(&t.permissions, required)
    };
    tokens
        .iter()
        .find(|t| t.name == PANEL_TOKEN)
        .filter(|t| usable(t))
        .or_else(|| tokens.iter().find(|t| usable(t)))
        .and_then(|t| t.token.clone().map(|secret| (t.name.clone(), secret)))
}

/// The mod's own error body: `{"Error":{"Code","Message"}}`.
fn pd_error(body: &str) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = &value["Error"];
    Some((
        error["Code"].as_str().unwrap_or("UNKNOWN").to_owned(),
        error["Message"].as_str().unwrap_or("").to_owned(),
    ))
}

/// Turn a failed call into the reason a human needs. PalDefender answers
/// 404 for a disabled API, a wrong port and a bad token alike; this is the
/// diagnosis that 404 never gave.
fn explain(failure: omnipal_server::palworld::rest::PdFailure, port: u16) -> ApiError {
    use omnipal_server::palworld::rest::PdFailure as F;
    match failure {
        F::NotRunning => ApiError::conflict(
            "The server is not running; PalDefender's REST API only exists while the server runs",
        ),
        F::Refused => ApiError::conflict(format!(
            "Nothing is listening on port {port} inside the server container. Either PalDefender's \
             REST API is still disabled, the server has not been restarted since it was enabled, \
             or RESTConfig.json names another port. If {port} is the game's own REST port, the \
             game's HTTP server owns it and the mod serves nothing there."
        )),
        F::AuthRejected => ApiError::conflict(
            "RCON rejected the admin password; it differs from PalWorldSettings.ini's AdminPassword",
        ),
        F::NoAnswer => ApiError::unavailable(
            "PalDefender accepted the connection but did not answer in time",
            Some(10),
        ),
        F::Transport(code, err) => ApiError::conflict(format!(
            "Could not reach PalDefender inside the container ({code}): {err}"
        )),
    }
}

/// Why nothing answered on PalDefender's configured `port` inside the
/// container, from what is actually there: a host-side alias port put in
/// RESTConfig.json by mistake, the game's own REST port, and the ports
/// something really listens on in the container right now.
async fn refused_detail(svc: &Instance, port: u16) -> String {
    let record = svc.record();
    let ini = WorldSettings::parse(
        &std::fs::read_to_string(svc.paths.palworld_settings_path()).unwrap_or_default(),
    );
    let mut out = Vec::new();
    // The usual mistake: `17994:17993` publishes container port 17993 on host
    // port 17994, and 17994 ends up in RESTConfig.json. The mod listens
    // inside the container, so it needs the container side.
    let docker = record.docker_config();
    if let Some(alias) = docker.extra_ports.iter().find(|p| {
        p.proto == omnipal_server::instances::PortProto::Tcp
            && p.host == port
            && p.container_port() != port
    }) {
        out.push(format!(
            "{port} is a HOST port of this instance (published to container port {c}). \
             RESTConfig.json must name the port inside the container: set its Port to {c} \
             and restart.",
            c = alias.container_port()
        ));
    }
    if docker.rest.expose.is_published()
        && docker.rest.host_port == port
        && ini.rest_api_port() != port
    {
        out.push(format!(
            "{port} is the host port the game's REST API is exposed on, not a port inside the \
             container."
        ));
    }
    if let Some(listening) = omnipal_server::instances::container_tcp_listeners(
        &omnipal_server::instances::container_name(&record.id),
    )
    .await
    {
        let named: Vec<String> = listening
            .iter()
            .map(|p| {
                if *p == ini.rest_api_port() {
                    format!("{p} (the game's REST API)")
                } else if ini.rcon_enabled() && *p == ini.rcon_port() {
                    format!("{p} (RCON)")
                } else {
                    p.to_string()
                }
            })
            .collect();
        out.push(if named.is_empty() {
            "Nothing listens on any TCP port inside the container yet (still booting?).".to_owned()
        } else {
            format!(
                "Listening on TCP inside the container right now: {}.",
                named.join(", ")
            )
        });
    }
    out.join(" ")
}

/// One proxied PalDefender route. `GET` relays as-is; `POST` forwards the
/// JSON body. Upstream errors come back with the mod's own code and message
/// and, for the ambiguous ones, what they actually mean here.
pub(super) async fn proxy(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    m: &Method,
    route: &str,
    b: &Value,
) -> Result<axum::response::Response> {
    let pd = require_installed(svc)?;
    let Some((permission, required)) = route_gate(route) else {
        return Err(ApiError::missing("Unknown PalDefender route"));
    };
    let expected = if required.ends_with(".Read") {
        Method::GET
    } else {
        Method::POST
    };
    if *m != expected {
        return Err(ApiError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            format!("Use {expected} for {route}"),
        ));
    }
    s.require_for(u, permission, svc).await?;
    let status = svc.server.snapshot().status;
    if status != Status::Running {
        return Err(rest_unavailable(status));
    }
    let config = pd.read_rest_config();
    if !config.enabled {
        return Err(ApiError::conflict(
            "PalDefender's REST API is switched off for this instance; enable it on the \
             PalDefender page (the server must be restarted to load it)",
        ));
    }
    let Some((token_name, token)) = token_for(&pd, required) else {
        return Err(ApiError::conflict(format!(
            "No PalDefender REST token carries {required}. Create one on the PalDefender page; \
             the server loads tokens at boot, so restart it (or call ReloadConfig) first."
        )));
    };
    let method = if *m == Method::GET { "GET" } else { "POST" };
    let body = (*m == Method::POST).then(|| b.to_string());
    let reply = match svc
        .rest
        .pdapi(config.port, &token, method, route, body.as_deref())
        .await
    {
        Ok(reply) => reply,
        Err(e) => {
            let refused = matches!(e, omnipal_server::palworld::rest::PdFailure::Refused);
            let mut err = explain(e, config.port);
            if refused {
                let detail = refused_detail(svc, config.port).await;
                if !detail.is_empty() {
                    err.message = format!("{} {detail}", err.message);
                }
            }
            return Err(err);
        }
    };
    if (200..300).contains(&reply.status) {
        let value: Value =
            serde_json::from_str(&reply.body).unwrap_or_else(|_| json!({"raw": reply.body}));
        return Ok(data_response(value));
    }
    let (code, message) = pd_error(&reply.body).unwrap_or_default();
    let detail = match reply.status {
        401 => format!(
            "PalDefender rejected the panel's token '{token_name}' (INVALID_TOKEN): the server \
             has not loaded it since it was created — restart the server"
        ),
        403 => format!(
            "Token '{token_name}' lacks the permission {required} (MISSING_PERMISSION). \
             PalDefender also answers this while the world is still starting."
        ),
        404 => format!(
            "PalDefender has no route '{route}' on port {} — RESTConfig.json's Port is wrong, \
             or the mod is not loaded",
            config.port
        ),
        _ => format!("PalDefender answered {} {code}: {message}", reply.status),
    };
    // Only the mod's own 400 is the caller's mistake. Its 401/403/404 are
    // upstream faults: passing a 401 through would read as an expired panel
    // session, and a 404 as a missing panel route.
    Err(ApiError::new(
        if reply.status == 400 {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::BAD_GATEWAY
        },
        detail,
    ))
}

/// `GET /paldefender`: installed, loadable, version, REST and file facts.
pub(super) async fn overview(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    let mut status = pd.status();
    status["running"] = json!(svc.server.snapshot().status == Status::Running);
    Ok(status)
}

/// `GET /paldefender/rest`: the config document and the tokens (names and
/// permissions only — secrets are shown once, at creation).
pub(super) async fn rest_status(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    let config = pd.read_rest_config();
    let tokens: Vec<Value> = pd
        .list_tokens()
        .into_iter()
        .map(|mut t| {
            t.token = None;
            serde_json::to_value(&t).unwrap_or(Value::Null)
        })
        .collect();
    Ok(json!({
        "exists": config.exists,
        "enabled": config.enabled,
        "port": config.port,
        "config": config.raw,
        "tokens": tokens,
        // The mod reads RESTConfig.json and tokens when it boots.
        "restart_required": true,
        "panel_token": tokens.iter().any(|t| t["name"] == PANEL_TOKEN),
    }))
}

/// `PUT /paldefender/rest` `{enabled?, port?}`.
pub(super) async fn rest_configure(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let enabled = match b.get("enabled") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(v)) => Some(*v),
        Some(_) => return Err(ApiError::bad("'enabled' must be true or false")),
    };
    let port = match b.get("port") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let port = v
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p != 0)
                .ok_or_else(|| ApiError::bad("'port' must be a port number, 1..65535"))?;
            Some(port)
        }
    };
    if enabled.is_none() && port.is_none() {
        return Err(ApiError::bad("Nothing to update: pass 'enabled' or 'port'"));
    }
    // The game's own REST port belongs to the game's HTTP server; PalDefender
    // binding to it serves nothing while its log still says "OK" (the
    // silent port conflict from the field report).
    let ini = WorldSettings::parse(
        &std::fs::read_to_string(svc.paths.palworld_settings_path()).unwrap_or_default(),
    );
    let game_rest = ini.get("RESTAPIPort").and_then(|p| p.parse::<u16>().ok());
    // RCON listens in the same container on TCP too: one of them would lose.
    if let Some(port) = port
        && ini.rcon_enabled()
        && ini.rcon_port() == port
    {
        return Err(ApiError::bad(format!(
            "Port {port} is RCON's port inside the container; PalDefender needs a port of its own. \
             Its default is 17993."
        )));
    }
    // A host-side alias (`17994:17993`) is not where the mod listens.
    if let Some(port) = port
        && let Some(alias) = svc.record().docker_config().extra_ports.iter().find(|p| {
            p.proto == omnipal_server::instances::PortProto::Tcp
                && p.host == port
                && p.container_port() != port
        })
    {
        return Err(ApiError::bad(format!(
            "Port {port} is a host port of this instance, published to container port {c}. \
             PalDefender listens inside the container: use {c} here.",
            c = alias.container_port()
        )));
    }
    if let Some(port) = port
        && game_rest == Some(port)
    {
        return Err(ApiError::bad(format!(
            "Port {port} is the game's own REST API port; PalDefender cannot serve on it. \
             Its default is 17993."
        )));
    }
    let config = pd
        .write_rest_config(enabled, port)
        .await
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    s.audit(
        u,
        "paldefender.rest_config",
        &format!("enabled={} port={}", config.enabled, config.port),
        "mods",
    )
    .await
    .ok();
    let mut v = success(if config.enabled {
        "PalDefender REST API enabled — restart the server to load it"
    } else {
        "PalDefender REST API disabled — restart the server to apply"
    });
    v["enabled"] = json!(config.enabled);
    v["port"] = json!(config.port);
    v["restart_required"] = json!(true);
    Ok(v)
}

/// `POST /paldefender/rest/tokens` `{name?, permissions?}`: the secret comes
/// back exactly once.
pub(super) async fn rest_create_token(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let name = optional_string(b, "name", "");
    let permissions = b.get("permissions").filter(|p| !p.is_null());
    let token = pd
        .create_token(
            if name.trim().is_empty() {
                None
            } else {
                Some(name)
            },
            permissions,
        )
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    s.audit(
        u,
        "paldefender.token_create",
        &format!("{} ({})", token.name, token.permissions.join(", ")),
        "mods",
    )
    .await
    .ok();
    let mut v = success(format!(
        "Token '{}' created. PalDefender loads tokens when the server starts — restart it \
         (or call ReloadConfig) before using it.",
        token.name
    ));
    v["token"] = serde_json::to_value(&token).map_err(anyhow::Error::from)?;
    v["restart_required"] = json!(true);
    Ok(v)
}

/// `DELETE /paldefender/rest/tokens/{name}`.
pub(super) async fn rest_delete_token(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    name: &str,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let removed = pd
        .delete_token(name)
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    if !removed {
        return Err(ApiError::missing("No such token"));
    }
    s.audit(u, "paldefender.token_delete", name, "mods")
        .await
        .ok();
    let mut v = success(format!(
        "Token '{name}' deleted; restart the server to drop it"
    ));
    v["restart_required"] = json!(true);
    Ok(v)
}

/// `POST /paldefender/rest/test`: ask the mod for its version and say
/// exactly why it did not work when it did not.
pub(super) async fn rest_test(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    let config = pd.read_rest_config();
    let mut report = json!({
        "ok": false,
        "port": config.port,
        "enabled": config.enabled,
        "token": Value::Null,
        "problem": Value::Null,
        "message": "",
        "version": Value::Null,
    });
    let problem = |report: &mut Value, code: &str, message: String| {
        report["problem"] = json!(code);
        report["message"] = json!(message);
    };
    if !config.enabled {
        problem(
            &mut report,
            "disabled",
            format!(
                "PalDefender's REST API is disabled (RESTConfig.json: \"Enabled\": false). Turn it \
                 on and restart the server; it listens on port {} once loaded.",
                config.port
            ),
        );
        return Ok(report);
    }
    let status = svc.server.snapshot().status;
    if status != Status::Running {
        problem(
            &mut report,
            "not_running",
            format!(
                "The server is {}; the REST API can only be tested while it runs.",
                status.as_str()
            ),
        );
        return Ok(report);
    }
    let Some((token_name, token)) = token_for(&pd, "REST.Version.Read") else {
        problem(
            &mut report,
            "no_token",
            "No token file can read the API (REST.Version.Read or REST.*). Create one on this \
             page and restart the server."
                .to_owned(),
        );
        return Ok(report);
    };
    report["token"] = json!(token_name);
    match svc
        .rest
        .pdapi(config.port, &token, "GET", "version", None)
        .await
    {
        Ok(reply) if (200..300).contains(&reply.status) => {
            report["ok"] = json!(true);
            report["message"] = json!(format!(
                "PalDefender's REST API is answering on port {} (token '{token_name}').",
                config.port
            ));
            report["version"] =
                serde_json::from_str(&reply.body).unwrap_or_else(|_| json!({"raw": reply.body}));
        }
        Ok(reply) => {
            let (code, message) = pd_error(&reply.body).unwrap_or_default();
            let what = match reply.status {
                401 => format!(
                    "The server has not loaded token '{token_name}' (401 {code}). Tokens are read \
                     at boot: restart the server, or POST ReloadConfig."
                ),
                403 => format!(
                    "Token '{token_name}' cannot read the version endpoint (403 {code}); it \
                     needs REST.Version.Read or REST.*. This can also mean the world is still \
                     starting."
                ),
                404 => format!(
                    "Port {} answered, but with no PalDefender route (404 {code}). That port is \
                     the game's own REST API, or another build of the mod: set RESTConfig.json's \
                     Port to where PalDefender really listens (default 17993).",
                    config.port
                ),
                other => format!("PalDefender answered {other} {code}: {message}"),
            };
            problem(&mut report, "rejected", what);
        }
        Err(failure) => {
            let code = match &failure {
                omnipal_server::palworld::rest::PdFailure::NotRunning => "not_running",
                omnipal_server::palworld::rest::PdFailure::Refused => "refused",
                omnipal_server::palworld::rest::PdFailure::NoAnswer => "timeout",
                omnipal_server::palworld::rest::PdFailure::AuthRejected => "rejected",
                omnipal_server::palworld::rest::PdFailure::Transport(..) => "transport",
            };
            let refused = matches!(failure, omnipal_server::palworld::rest::PdFailure::Refused);
            let explained = explain(failure, config.port);
            let mut message = explained.message;
            if refused {
                let detail = refused_detail(svc, config.port).await;
                if !detail.is_empty() {
                    message = format!("{message} {detail}");
                }
            }
            problem(&mut report, code, message);
        }
    }
    Ok(report)
}

/// `GET /paldefender/config`.
pub(super) async fn config_get(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    let config = pd.read_config();
    Ok(json!({
        "exists": config.is_some(),
        // Generated on the mod's first start; until then there is nothing to edit.
        "config": config.unwrap_or(Value::Null),
        "running": svc.server.snapshot().status == Status::Running,
    }))
}

/// `PUT /paldefender/config` `{values: {key: value}}`.
pub(super) async fn config_put(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let values = b
        .get("values")
        .and_then(Value::as_object)
        .ok_or_else(|| ApiError::bad("'values' must be an object of setting name to value"))?;
    let (saved, changed) = pd
        .patch_config(values)
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    if !changed.is_empty() {
        s.audit(u, "paldefender.config", &changed.join(", "), "mods")
            .await
            .ok();
    }
    let mut v = success(if changed.is_empty() {
        "No changes".to_owned()
    } else if svc.server.snapshot().status == Status::Running {
        format!(
            "Saved {}. Send /reloadcfg (Commands tab) or POST ReloadConfig to apply without a \
             restart.",
            changed.join(", ")
        )
    } else {
        format!("Saved {}.", changed.join(", "))
    });
    v["changed"] = json!(changed);
    v["config"] = saved;
    Ok(v)
}

/// `GET /paldefender/banlist`: the mod's own records.
pub(super) async fn banlist(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    let path = pd.banlist_path();
    let text = tokio::fs::read_to_string(&path).await.unwrap_or_default();
    let doc: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok(json!({"exists": path.is_file(), "banlist": doc}))
}

/// `GET /paldefender/pals/{kind}`.
pub(super) async fn pals_list(svc: &Arc<Instance>, kind: &str) -> Result<Value> {
    let pd = require_installed(svc)?;
    let kind = PalsKind::parse(kind)
        .ok_or_else(|| ApiError::bad("'kind' must be template, summon or rule"))?;
    let files: Vec<Value> = pd
        .list_pals(kind)
        .iter()
        .map(|f| serde_json::to_value(f).unwrap_or(Value::Null))
        .collect();
    Ok(json!({"kind": kind, "files": files}))
}

/// `PUT /paldefender/pals/{kind}/{name}` `{content}`.
pub(super) async fn pals_save(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    kind: &str,
    name: &str,
    b: &Value,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let kind = PalsKind::parse(kind)
        .ok_or_else(|| ApiError::bad("'kind' must be template, summon or rule"))?;
    let content = value_string(b, "content")?;
    let doc = pd
        .save_pal(kind, name, content)
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    s.audit(
        u,
        "paldefender.pal_save",
        &format!(
            "{}/{}",
            kind.dir_name(),
            name.trim().trim_end_matches(".json")
        ),
        "mods",
    )
    .await
    .ok();
    let mut v = success(format!(
        "Saved {}. PalDefender reads it the next time a command or REST call uses it.",
        name.trim().trim_end_matches(".json")
    ));
    v["file"] = doc;
    Ok(v)
}

/// `DELETE /paldefender/pals/{kind}/{name}`.
pub(super) async fn pals_delete(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    kind: &str,
    name: &str,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let kind = PalsKind::parse(kind)
        .ok_or_else(|| ApiError::bad("'kind' must be template, summon or rule"))?;
    if !pd
        .delete_pal(kind, name)
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?
    {
        return Err(ApiError::missing("No such Pal file"));
    }
    s.audit(
        u,
        "paldefender.pal_delete",
        &format!("{}/{}", kind.dir_name(), name),
        "mods",
    )
    .await
    .ok();
    Ok(success("Deleted"))
}

/// What RCON looks like for this instance: the game's own settings decide
/// whether anything listens (the mod hooks the game's RCON server).
fn rcon_facts(svc: &Instance) -> (bool, u16, bool) {
    let doc = WorldSettings::parse(
        &std::fs::read_to_string(svc.paths.palworld_settings_path()).unwrap_or_default(),
    );
    let enabled = doc.rcon_enabled();
    let port = doc.rcon_port();
    let password = !doc.admin_password().is_empty();
    (enabled, port, password)
}

/// `GET /paldefender/commands`.
pub(super) async fn commands(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    let (enabled, port, password) = rcon_facts(svc);
    let mut catalog = pd_commands::catalog();
    catalog["rcon"] = json!({
        "enabled": enabled, "port": port, "password_set": password,
        "base64": pd.status()["rcon_base64"],
    });
    catalog["running"] = json!(svc.server.snapshot().status == Status::Running);
    Ok(catalog)
}

/// `POST /paldefender/rcon/enable`: switch the game's RCON on. The mod's
/// commands travel over it; the setting only applies at the next start.
pub(super) async fn rcon_enable(s: &AppState, svc: &Arc<Instance>, u: &User) -> Result<Value> {
    let pd = require_installed(svc)?;
    let _lock = s.edits.lock().await;
    let text = tokio::fs::read_to_string(svc.paths.palworld_settings_path())
        .await
        .map_err(|_| {
            ApiError::conflict(
                "Could not read PalWorldSettings.ini. Check the server files before enabling RCON.",
            )
        })?;
    let mut doc = WorldSettings::parse(&text);
    let rest = pd.read_rest_config();
    if (rest.enabled && rest.port == doc.rcon_port()) || doc.rest_api_port() == doc.rcon_port() {
        return Err(ApiError::conflict(
            "RCON needs a different port from both REST APIs",
        ));
    }
    doc.set_bool("RCONEnabled", true)
        .map_err(|e| ApiError::bad(e.to_string()))?;
    atomic_write_shared(
        &svc.paths.palworld_settings_path(),
        doc.to_ini_text().as_bytes(),
    )
    .await?;
    drop(_lock);
    s.audit(u, "paldefender.rcon_enable", "RCONEnabled", "mods")
        .await
        .ok();
    let mut v = success("RCON enabled — restart the server; PalDefender's commands then work here");
    v["restart_required"] = json!(svc.server.snapshot().status != Status::Stopped);
    Ok(v)
}

/// `POST /paldefender/command` `{command}`: one RCON command. RCON is a
/// full admin channel (it bypasses the mod's `adminCheats` list), so this is
/// gated like mod management, which already allows arbitrary mod DLLs.
pub(super) async fn command(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let pd = require_installed(svc)?;
    let plan = pd_commands::preview(b)?;
    if plan["destructive"] == true && b["confirm"] != true {
        return Err(ApiError::conflict(
            "This removes data. Review the preview, then supply confirm=true to execute it.",
        ));
    }
    let command = plan["command"].as_str().expect("validated command");
    let (enabled, port, password) = rcon_facts(svc);
    if !enabled {
        return Err(ApiError::conflict(
            "RCON is switched off for this server, so PalDefender's commands cannot be sent. \
             Enable it first (PalDefender → Commands → Enable RCON), then restart the server.",
        ));
    }
    if !password {
        return Err(ApiError::conflict(
            "RCON requires a nonempty AdminPassword in World Settings",
        ));
    }
    let status = svc.server.snapshot().status;
    if status != Status::Running {
        return Err(rest_unavailable(status));
    }
    let base64 = pd.status()["rcon_base64"] == true;
    let output = svc.rest.rcon(port, command, base64).await.map_err(|e| {
        use omnipal_server::palworld::rest::PdFailure;
        match e {
            PdFailure::Refused => ApiError::conflict(format!("RCON is not listening on port {port}. Check RCONPort and restart after enabling RCON.")),
            PdFailure::NoAnswer => ApiError::new(StatusCode::GATEWAY_TIMEOUT,
                "RCON did not return a complete reply. Check the game before repeating this command."),
            _ => explain(e, port),
        }
    })?;
    // Audit the verb and instance, never private messages or raw credentials.
    s.audit_instance(
        u,
        "paldefender.command",
        plan["name"].as_str().unwrap_or_default(),
        "mods",
        &svc.record().id,
    )
    .await
    .ok();
    let parsed = serde_json::from_str::<Value>(&output).ok();
    let refused = parsed.as_ref().is_some_and(|v| {
        v["success"] == false || v["ok"] == false || !v["Error"].is_null() || v["Success"] == false
    }) || [
        "error:",
        "unknown command",
        "invalid command",
        "invalid argument",
        "command not found",
    ]
    .iter()
    .any(|prefix| output.to_ascii_lowercase().starts_with(prefix));
    Ok(json!({
        "command": command, "output": output, "data": parsed,
        "success": !refused, "ok": !refused,
        "result": if refused { "rejected" } else if output.is_empty() { "empty" } else { "reply" },
    }))
}

/// `GET /paldefender/logs`: which log folders exist, for the Console page.
pub(super) async fn logs(svc: &Arc<Instance>) -> Result<Value> {
    let pd = require_installed(svc)?;
    Ok(json!({
        "main": pd.logs_dir(false).is_dir(),
        "restapi": pd.logs_dir(true).is_dir(),
    }))
}

/// Dispatch every `/paldefender/...` route. `q` is accepted for signature
/// parity with the other dispatchers.
pub(super) async fn dispatch(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    m: &Method,
    p: &[&str],
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Value> {
    let read = *m == Method::GET;
    let create = *m == Method::POST;
    let write = *m == Method::PUT;
    let delete = *m == Method::DELETE;
    // `p` starts at "paldefender". Changing the mod's files needs
    // MODS_MANAGE; reads need the permission of the data they expose.

    Ok(match p {
        ["paldefender"] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            overview(svc).await?
        }
        ["paldefender", "rest"] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            rest_status(svc).await?
        }
        ["paldefender", "rest"] if write => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            rest_configure(s, svc, u, b).await?
        }
        ["paldefender", "rest", "tokens"] if create => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            rest_create_token(s, svc, u, b).await?
        }
        ["paldefender", "rest", "tokens", name] if delete => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            rest_delete_token(s, svc, u, name).await?
        }
        ["paldefender", "rest", "test"] if create => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            rest_test(svc).await?
        }
        ["paldefender", "config"] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            config_get(svc).await?
        }
        ["paldefender", "config"] if write => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            config_put(s, svc, u, b).await?
        }
        ["paldefender", "banlist"] if read => {
            s.require_for(u, "PLAYERS_VIEW", svc).await?;
            banlist(svc).await?
        }
        ["paldefender", "pals", kind] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            pals_list(svc, kind).await?
        }
        ["paldefender", "pals", kind, name] if write => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            pals_save(s, svc, u, kind, name, b).await?
        }
        ["paldefender", "pals", kind, name] if delete => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            pals_delete(s, svc, u, kind, name).await?
        }
        ["paldefender", "commands"] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            commands(svc).await?
        }
        ["paldefender", "catalog"] if read => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            require_installed(svc)?;
            pd_commands::search(q)?
        }
        ["paldefender", "command", "preview"] if create => {
            s.require_for(u, "MODS_VIEW", svc).await?;
            require_installed(svc)?;
            pd_commands::preview(b)?
        }
        ["paldefender", "command"] if create => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            command(s, svc, u, b).await?
        }
        ["paldefender", "rcon", "enable"] if create => {
            s.require_for(u, "MODS_MANAGE", svc).await?;
            rcon_enable(s, svc, u).await?
        }
        ["paldefender", "logs"] if read => {
            s.require_for(u, "CONSOLE_VIEW", svc).await?;
            logs(svc).await?
        }
        _ => return Err(ApiError::missing("Endpoint not found")),
    })
}
