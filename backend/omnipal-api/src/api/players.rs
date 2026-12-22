//! Player endpoints: who is online (game REST API), the persistent join/leave
//! history, the panel's ban ledger (the game never lists its bans), and the
//! moderation actions (kick / ban / unban / whitelist / forget).
use omnipal_core::error::{ApiError, Result};
use omnipal_server::{
    instances::Instance,
    palworld::{bans::BanLedger, whitelist},
    players::key_of,
    server::Status,
};
use serde_json::{Value, json};
use std::sync::Arc;

use super::helpers::{optional_string, success, value_string};
use super::state::AppState;
use super::whitelist::{clean_identity, clean_name};
use crate::auth::User;

fn clean_reason(raw: &str) -> Result<String> {
    let text = raw.trim();
    if text.len() > 200 || text.contains(['\n', '\r', '\0', '"', '\\']) {
        return Err(ApiError::bad(
            "Reason must be one line of at most 200 characters without quotes",
        ));
    }
    Ok(text.to_owned())
}

/// `GET /players`: the live list from the game, reconciled into the history.
pub(super) async fn list_online(svc: &Arc<Instance>) -> Result<Value> {
    let running = svc.server.snapshot().status == Status::Running;
    if !running {
        svc.players.reconcile(&[], chrono::Utc::now().timestamp());
        return Ok(json!({"count": 0, "players": [], "rest_ok": false, "running": false}));
    }
    match svc.rest.players().await {
        Ok(players) => {
            svc.players
                .reconcile(&players, chrono::Utc::now().timestamp());
            let list: Vec<Value> = players
                .iter()
                .map(|p| {
                    json!({
                        "name": p.name,
                        "account_name": p.account_name,
                        "user_id": p.user_id,
                        "player_id": p.player_id,
                        "ip": p.ip,
                        "ping": p.ping,
                        "level": p.level,
                        "steam_id64": p.steam_id64(),
                        "loading": p.is_loading(),
                    })
                })
                .collect();
            let count = list.len();
            Ok(json!({"count": count, "players": list, "rest_ok": true, "running": true}))
        }
        Err(e) => Ok(json!({
            "count": 0, "players": [], "rest_ok": false, "running": true,
            "error": format!("Game REST API unreachable: {e}"),
        })),
    }
}

/// `GET /players/known`: history + whitelist + ban ledger.
pub(super) async fn known(svc: &Arc<Instance>) -> Result<Value> {
    let whitelist = whitelist::Whitelist::load(&svc.paths.whitelist_path);
    let bans = BanLedger::load(&svc.bans_path());
    let records = svc.players.list();
    let list: Vec<Value> = records
        .iter()
        .map(|r| {
            let key = r
                .user_id
                .clone()
                .map(|u| key_of(&u, &r.name))
                .unwrap_or_else(|| key_of("", &r.name));
            json!({
                "key": key,
                "name": r.name, "user_id": r.user_id, "player_id": r.player_id,
                "account_name": r.account_name, "level": r.level, "last_ip": r.last_ip,
                "first_seen": r.first_seen, "last_seen": r.last_seen,
                "sessions": r.sessions, "playtime_secs": r.playtime_secs, "online_since": r.online_since,
                "whitelisted": whitelist.allowed(r.user_id.as_deref().unwrap_or_default(), &r.name),
                "banned": r.user_id.as_deref().is_some_and(|u| bans.is_banned(u)),
            })
        })
        .collect();
    Ok(json!({
        "players": list,
        "whitelist": serde_json::to_value(&whitelist).map_err(|e| anyhow::anyhow!("serialize: {e}"))?,
        "bans": serde_json::to_value(&bans.entries).map_err(|e| anyhow::anyhow!("serialize: {e}"))?,
        "running": svc.server.snapshot().status == Status::Running,
    }))
}

/// `GET /players/bans`
pub(super) async fn list_bans(svc: &Arc<Instance>) -> Result<Value> {
    let bans = BanLedger::load(&svc.bans_path());
    Ok(json!(bans.entries))
}

/// `POST /players/bans` — ban through the game REST API and record it.
pub(super) async fn ban(s: &AppState, svc: &Arc<Instance>, u: &User, b: &Value) -> Result<Value> {
    let userid = clean_identity(b["userid"].as_str())?
        .ok_or_else(|| ApiError::bad("'userid' is required"))?;
    let name = clean_name(b["name"].as_str())?;
    let reason = clean_reason(optional_string(b, "reason", ""))?;
    if svc.server.snapshot().status != Status::Running {
        return Err(ApiError::conflict(
            "The server must be running to ban a player",
        ));
    }
    svc.rest
        .ban(&userid, &reason)
        .await
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    let mut ledger = BanLedger::load(&svc.bans_path());
    ledger.record(&userid, name.as_deref(), Some(&reason), &u.username);
    ledger
        .save(&svc.bans_path())
        .await
        .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    s.audit(u, "players.ban", &userid, "player").await.ok();
    Ok(success(format!("{userid} banned")))
}

/// `DELETE /players/bans/{userid}` — unban and drop from the ledger.
pub(super) async fn unban(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    userid: &str,
) -> Result<Value> {
    let userid = clean_identity(Some(userid))?.ok_or_else(|| ApiError::bad("invalid userid"))?;
    if svc.server.snapshot().status == Status::Running {
        svc.rest
            .unban(&userid)
            .await
            .map_err(|e| ApiError::conflict(e.to_string()))?;
    }
    let mut ledger = BanLedger::load(&svc.bans_path());
    ledger.remove(&userid);
    ledger
        .save(&svc.bans_path())
        .await
        .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    s.audit(u, "players.unban", &userid, "player").await.ok();
    Ok(success(format!("{userid} unbanned")))
}

/// `POST /players/action` `{action, target, reason?, userid?}`.
pub(super) async fn action(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let action = value_string(b, "action")?;
    let permission = match action {
        "kick" => "PLAYERS_KICK",
        "ban" | "unban" | "whitelist_add" | "whitelist_remove" => "PLAYERS_BAN",
        "forget" => "PLAYERS_BAN",
        _ => return Err(ApiError::bad("Invalid player action")),
    };
    s.require_for(u, permission, svc).await?;
    let target = value_string(b, "target")?.trim().to_owned();
    let reason = clean_reason(optional_string(b, "reason", ""))?;
    // Resolve the target to a userId: explicit `userid`, a history record
    // (by userId or name), or the raw target when it already looks like one.
    let explicit = clean_identity(b["userid"].as_str())?;
    let record = svc
        .players
        .resolve_target(&target, explicit.as_deref())
        .map_err(|e| ApiError::conflict(e.to_string()))?;
    let userid = explicit
        .or_else(|| record.as_ref().and_then(|r| r.user_id.clone()))
        .or_else(|| {
            (record.is_none() && target.contains('_') && !target.contains(':'))
                .then(|| target.clone())
        });
    let name = record.as_ref().map(|r| r.name.clone());
    let running = svc.server.snapshot().status == Status::Running;
    let message = match action {
        "kick" => {
            let userid = userid.ok_or_else(|| {
                ApiError::conflict("That player has no userId yet; they must join once")
            })?;
            if !running {
                return Err(ApiError::conflict(
                    "The server must be running to kick a player",
                ));
            }
            svc.rest
                .kick(&userid, &reason)
                .await
                .map_err(|e| ApiError::conflict(e.to_string()))?;
            format!("{userid} kicked")
        }
        "ban" => {
            let body = json!({"userid": userid, "name": name, "reason": reason});
            return ban(s, svc, u, &body).await;
        }
        "unban" => {
            let userid = userid.ok_or_else(|| ApiError::bad("'userid' is required"))?;
            return unban(s, svc, u, &userid).await;
        }
        "whitelist_add" => {
            let body = json!({"userid": userid, "name": name});
            return super::whitelist::add(s, svc, u, &body).await;
        }
        "whitelist_remove" => {
            let list = whitelist::Whitelist::load(&svc.paths.whitelist_path);
            // An entry can still identify a player by name only.
            let bound =
                userid.filter(|id| list.entries.iter().any(|e| e.userid.as_ref() == Some(id)));
            let body = json!({"userid": bound, "name": name});
            return super::whitelist::remove(s, svc, u, &body).await;
        }
        "forget" => {
            let key = record
                .as_ref()
                .map(|r| {
                    r.user_id
                        .clone()
                        .map(|u| key_of(&u, &r.name))
                        .unwrap_or_else(|| key_of("", &r.name))
                })
                .ok_or_else(|| ApiError::missing("No history for that player"))?;
            if !svc.players.forget(&key) {
                return Err(ApiError::missing("No history for that player"));
            }
            format!("Forgot {target}'s history")
        }
        _ => unreachable!("validated above"),
    };
    s.audit(u, &format!("players.{action}"), &target, "player")
        .await
        .ok();
    Ok(json!({"success": true, "message": message}))
}
