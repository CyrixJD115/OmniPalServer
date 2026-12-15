//! Game REST API proxy: the panel forwards to the instance's own game REST
//! API through `docker exec rest-cli`, so the panel UI/API can announce,
//! save, shut down, kick, ban, and read metrics without ever publishing the
//! game's REST port. Also: installed/latest server build facts.
use omnipal_core::error::{ApiError, Result};
use omnipal_server::{
    instances::Instance,
    palworld::{rest::RestClient, version},
    server::Status,
};
use serde_json::{Value, json};
use std::sync::Arc;

use super::helpers::{optional_string, value_string};
use super::state::AppState;
use crate::auth::User;

/// The latest public build, shared with the supervisor's checks through
/// one process-wide cache so the UI can poll without hammering steamcmd.net.
async fn latest_build() -> Value {
    match version::latest_cached(std::time::Duration::from_secs(600)).await {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    }
}

/// `GET /server/version`: installed build (bind-mounted Steam manifest),
/// latest public build, whether they differ, the running server's own
/// version string, the update policy, and how the last update went.
pub(super) async fn version_status(svc: &Arc<Instance>) -> Result<Value> {
    let installed = version::installed(&svc.paths.game);
    let latest = latest_build().await;
    let stale = version::is_stale(&installed, &latest);
    let snapshot = svc.server.snapshot();
    // The game's own version string ("v0.x.y"), only from a settled server.
    let game_version = if snapshot.status == Status::Running {
        tokio::time::timeout(std::time::Duration::from_secs(3), svc.rest.info())
            .await
            .ok()
            .and_then(|r| r.ok())
            .and_then(|info| info.version)
    } else {
        None
    };
    let record = svc.record();
    Ok(json!({
        "installed": installed,
        "latest": latest,
        "update_available": stale == Some(true),
        "game_version": game_version,
        "policy": svc.server.settings.borrow().updates.clone(),
        "last_update": snapshot.update,
        "updating": snapshot.status == Status::Updating,
        "steam_login": record.palworld.steam_username.is_some(),
        "ue4ss_version": record.palworld.ue4ss_version,
        "image": record
            .docker
            .as_ref()
            .and_then(|d| d.image.clone())
            .unwrap_or_else(|| svc.config.docker_image.clone()),
    }))
}

/// Forward one REST call. `api` is the game endpoint name; the body is
/// validated per endpoint (the game rejects anything else, but the panel
/// never forwards unvalidated text into a shell).
pub(super) async fn rest(svc: &Arc<Instance>, api: &str, b: &Value) -> Result<Value> {
    // Loading gate. Palworld's REST API answers BEFORE its world finished
    // loading, so "REST answered" was never proof of a healthy server: the
    // proxy used to relay a half-loaded world's numbers (and the old
    // process's, during a slow stop) to whoever asked. Nothing is relayed
    // until the supervisor has declared the instance `Running`, i.e. the
    // API has answered steadily for the settle window.
    let status = svc.server.snapshot().status;
    if status != Status::Running {
        return Err(rest_unavailable(status));
    }
    let rest: RestClient = svc.rest.clone();
    let result: anyhow::Result<Value> = match api {
        "info" => rest
            .info()
            .await
            .map(|v| serde_json::to_value(v).unwrap_or(Value::Null)),
        "metrics" => rest
            .metrics()
            .await
            .map(|v| serde_json::to_value(v).unwrap_or(Value::Null)),
        "settings" => rest.settings().await,
        "players" => rest
            .players()
            .await
            .map(|v| serde_json::to_value(v).unwrap_or(Value::Null)),
        "announce" => {
            let text = clean_message(optional_string(b, "message", ""))?;
            if text.is_empty() {
                return Err(ApiError::bad("'message' is required"));
            }
            rest.announce(&text)
                .await
                .map(|_| json!({"message": "Announced"}))
        }
        "save" => rest.save().await.map(|_| json!({"message": "World saved"})),
        "shutdown" => {
            let wait = b["waittime"].as_u64().unwrap_or(1).min(3600) as u32;
            let text = clean_message(optional_string(b, "message", ""))?;
            let text = if text.is_empty() {
                "Server is shutting down.".to_owned()
            } else {
                text
            };
            rest.shutdown(wait, &text)
                .await
                .map(|_| json!({"message": format!("Shutdown in {wait}s")}))
        }
        "kick" | "ban" | "unban" => {
            let userid = value_string(b, "userid")?.trim();
            let text = clean_message(optional_string(b, "message", ""))?;
            match api {
                "kick" => rest.kick(userid, &text).await,
                "ban" => rest.ban(userid, &text).await,
                _ => rest.unban(userid).await,
            }
            .map(|_| json!({"message": format!("{} {userid}", api)}))
        }
        _ => return Err(ApiError::missing("Unknown REST endpoint")),
    };
    result.map_err(|e| ApiError::conflict(format!("Game REST API call failed: {}", e)))
}

/// Why a game REST call is refused while the instance is not `Running`:
/// a transient `503` with `Retry-After` while the server is on its way up
/// (or down), and a plain `409` when it is simply off.
pub(super) fn rest_unavailable(status: Status) -> ApiError {
    match status {
        Status::Starting | Status::Restarting | Status::Updating | Status::Stopping => {
            ApiError::unavailable(
                format!(
                    "The server is {} and its world is not ready; nothing is relayed until it is. \
                 Retry in a few seconds or poll /server/status.",
                    status.as_str()
                ),
                Some(5),
            )
        }
        _ => ApiError::conflict(
            "The server is not running; the game REST API is only available while it runs",
        ),
    }
}

fn clean_message(text: &str) -> Result<String> {
    if text.len() > 500 || text.contains(['\n', '\r', '\0', '"', '\\']) {
        return Err(ApiError::bad(
            "message must be one line of at most 500 characters without quotes",
        ));
    }
    Ok(text.trim().to_owned())
}

/// `POST /server/update`: stop the server, update the game files with the
/// panel's SteamCMD job (the instance's Steam account when configured,
/// anonymous otherwise), and start it again. `guard_code` passes a one-time
/// Steam Guard code. Reported like every lifecycle action: accepted with an
/// id, not declared done.
pub(super) async fn update(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let guard_code = b["guard_code"]
        .as_str()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    svc.server
        .ensure_action_allowed("update")
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    let lock = svc.operations.clone().lock_owned().await;
    let server = svc.server.clone();
    let receipt = tokio::spawn(async move {
        let _lock = lock;
        server.update(guard_code).await
    })
    .await
    .map_err(anyhow::Error::from)?
    .map_err(|e| ApiError::conflict(e.to_string()))?;
    s.audit(u, "server.update", &receipt.message, "server")
        .await
        .ok();
    Ok(json!({
        "success": receipt.state != "failed",
        "message": format!(
            "{} — the server stops while SteamCMD downloads the latest build, then starts again; watch the console.",
            receipt.message
        ),
        "action_id": receipt.id,
        "state": receipt.state,
        "players_online": receipt.players_online,
    }))
}
