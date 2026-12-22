//! Whitelist endpoints. Palworld has no native whitelist; the panel polls
//! the game REST API and kicks players not on this list (see
//! `palworld::whitelist`). The list persists per instance in
//! `whitelist.yaml`.

use omnipal_core::error::{ApiError, Result};
use omnipal_server::{instances::Instance, palworld::whitelist::Whitelist};
use serde_json::Value;
use std::sync::Arc;

use super::helpers::success;
use super::state::AppState;
use crate::auth::User;

fn load(svc: &Instance) -> Whitelist {
    Whitelist::load(&svc.paths.whitelist_path)
}

/// `GET /whitelist`
pub(super) async fn list(svc: &Arc<Instance>) -> Result<Value> {
    let list = load(svc);
    Ok(serde_json::to_value(&list).map_err(|e| anyhow::anyhow!("serialize: {e}"))?)
}

/// `PUT /whitelist` `{enabled?, message?}` — toggle / message.
pub(super) async fn update(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let _lock = s.edits.lock().await;
    let mut list = load(svc);
    if let Some(enabled) = b["enabled"].as_bool() {
        list.enabled = enabled;
    }
    if let Some(message) = b["message"].as_str() {
        let message = message.trim();
        if message.len() > 200 || message.contains(['\n', '\r', '"', '\\']) {
            return Err(ApiError::bad(
                "message must be one line of at most 200 characters without quotes",
            ));
        }
        list.message = if message.is_empty() {
            Whitelist::default().message
        } else {
            message.to_owned()
        };
    }
    list.save(&svc.paths.whitelist_path)
        .await
        .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    drop(_lock);
    s.audit(
        u,
        "whitelist.update",
        if list.enabled { "on" } else { "off" },
        "player",
    )
    .await
    .ok();
    Ok(success(if list.enabled {
        format!("Whitelist enabled ({} entries)", list.entries.len())
    } else {
        "Whitelist disabled".into()
    }))
}

/// `POST /whitelist/entries` `{userid?, name?}` — add.
pub(super) async fn add(s: &AppState, svc: &Arc<Instance>, u: &User, b: &Value) -> Result<Value> {
    let userid = clean_identity(b["userid"].as_str())?;
    let name = clean_name(b["name"].as_str())?;
    if userid.is_none() && name.is_none() {
        return Err(ApiError::bad("'userid' or 'name' is required"));
    }
    let _lock = s.edits.lock().await;
    let mut list = load(svc);
    if !list.add(userid.clone(), name.clone(), &u.username) {
        return Err(ApiError::conflict("That player is already whitelisted"));
    }
    list.save(&svc.paths.whitelist_path)
        .await
        .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    drop(_lock);
    let who = userid.clone().or(name.clone()).unwrap_or_default();
    s.audit(u, "whitelist.add", &who, "player").await.ok();
    Ok(success(format!("Added {who} to the whitelist")))
}

/// `POST /whitelist/entries/delete` `{userid?, name?}` — remove.
pub(super) async fn remove(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let userid = clean_identity(b["userid"].as_str())?;
    let name = clean_name(b["name"].as_str())?;
    let _lock = s.edits.lock().await;
    let mut list = load(svc);
    if list.remove(userid.as_deref(), name.as_deref()) == 0 {
        return Err(ApiError::missing("No matching whitelist entry"));
    }
    list.save(&svc.paths.whitelist_path)
        .await
        .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    drop(_lock);
    let who = userid.or(name).unwrap_or_default();
    s.audit(u, "whitelist.remove", &who, "player").await.ok();
    Ok(success(format!("Removed {who} from the whitelist")))
}

pub(super) fn clean_identity(raw: Option<&str>) -> Result<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(id) => {
            if id.len() > 64
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            {
                return Err(ApiError::bad(
                    "userid must look like steam_7656…, gdk_…, or ps5_… (letters, digits, _, -)",
                ));
            }
            Ok(Some(id.to_owned()))
        }
    }
}

pub(super) fn clean_name(raw: Option<&str>) -> Result<Option<String>> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(name) => {
            if name.len() > 64 || name.contains(['\n', '\r', '\0', '"', '\\']) {
                return Err(ApiError::bad("Invalid player name"));
            }
            Ok(Some(name.to_owned()))
        }
    }
}
