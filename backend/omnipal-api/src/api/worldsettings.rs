//! World settings (`PalWorldSettings.ini`) and engine tuning (`Engine.ini`)
//! endpoints. The panel owns both files; the game container never
//! regenerates them (`DISABLE_GENERATE_SETTINGS/ENGINE=true`). Every write
//! is validated against the schema because the game reverts the WHOLE file
//! to defaults on any malformed value.

use omnipal_core::error::{ApiError, Result};
use omnipal_core::files::atomic_write_shared;
use omnipal_server::{
    instances::Instance,
    palworld::{
        engine::EngineIni,
        saves,
        settings::{self, WorldSettings},
        worlds,
    },
};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

use super::helpers::{success, value_string};
use super::state::AppState;

fn read_doc(svc: &Instance) -> WorldSettings {
    let text = std::fs::read_to_string(svc.paths.palworld_settings_path()).unwrap_or_default();
    WorldSettings::parse(&text)
}

fn read_engine(svc: &Instance) -> EngineIni {
    let text = std::fs::read_to_string(svc.paths.engine_ini_path()).unwrap_or_default();
    EngineIni::parse(&text)
}

/// Whether the server must be restarted for a change to apply: true while
/// any container is up — booting, running, stopping, or mid-restart.
fn running(svc: &Instance) -> bool {
    svc.server.snapshot().status.is_live()
}

/// `GET /worldsettings`: every setting with type, group, default, current
/// value, plus warnings derived from the world state.
pub(super) async fn list(s: &AppState, svc: &Arc<Instance>) -> Result<Value> {
    let _lock = s.edits.lock().await;
    let doc = read_doc(svc);
    let active = saves::active_world(&svc.paths.server);
    let world_option = saves::list_worlds(&svc.paths.save_games_dir())
        .into_iter()
        .find(|w| Some(w.id.as_str()) == active.as_deref())
        .is_some_and(|w| w.has_world_option);
    let entries = doc.describe();
    // The admin password is readable only through this (gated) endpoint and
    // is the one value the UI renders as a password field.
    Ok(json!({
        "file": "PalWorldSettings.ini",
        "exists": svc.paths.palworld_settings_path().is_file(),
        "entries": serde_json::to_value(&entries).map_err(|e| anyhow::anyhow!("serialize: {e}"))?,
        "managed_keys": settings::MANAGED_KEYS,
        "warnings": settings::warnings(&doc, world_option),
        "running": running(svc),
        "active_world": active,
        // Settings belong to a world: switching swaps them.
        "active_world_name": active
            .as_deref()
            .and_then(|id| worlds::label(&svc.paths, id)),
    }))
}

pub(super) async fn raw(s: &AppState, svc: &Arc<Instance>) -> Result<String> {
    let _lock = s.edits.lock().await;
    Ok(
        tokio::fs::read_to_string(svc.paths.palworld_settings_path())
            .await
            .unwrap_or_else(|_| WorldSettings::defaults().to_ini_text()),
    )
}

/// `PUT /worldsettings/raw`: validate the whole document, then write.
pub(super) async fn save_raw(s: &AppState, svc: &Arc<Instance>, b: &Value) -> Result<Value> {
    let text = value_string(b, "text")?;
    let doc = WorldSettings::parse(text);
    if !text.contains("OptionSettings=(") {
        return Err(ApiError::bad(
            "PalWorldSettings.ini must contain an OptionSettings=(…) line",
        ));
    }
    settings::validate_for_start(&doc).map_err(|e| ApiError::bad(e.to_string()))?;
    // One bad value makes the game ignore the whole file: refuse it here
    // instead of letting the server silently start on defaults.
    let problems = doc.problems();
    if !problems.is_empty() {
        return Err(ApiError::bad(format!(
            "Not saved, {} invalid value{}: {}",
            problems.len(),
            if problems.len() == 1 { "" } else { "s" },
            problems.join("; ")
        )));
    }
    let _lock = s.edits.lock().await;
    atomic_write_shared(
        &svc.paths.palworld_settings_path(),
        doc.to_ini_text().as_bytes(),
    )
    .await?;
    let mut v = success("PalWorldSettings.ini saved");
    v["restart_required"] = json!(running(svc));
    v["warnings"] = json!(settings::warnings(&doc, false));
    Ok(v)
}

/// `PUT /worldsettings/{key}`: typed single-key update.
pub(super) async fn set_key(
    s: &AppState,
    svc: &Arc<Instance>,
    key: &str,
    b: &Value,
) -> Result<Value> {
    let value = b
        .get("value")
        .cloned()
        .ok_or_else(|| ApiError::bad("'value' is required"))?;
    let _lock = s.edits.lock().await;
    let mut doc = read_doc(svc);
    doc.set(key, &value)
        .map_err(|e| ApiError::bad(e.to_string()))?;
    atomic_write_shared(
        &svc.paths.palworld_settings_path(),
        doc.to_ini_text().as_bytes(),
    )
    .await?;
    let mut v = success(format!("'{key}' updated"));
    v["restart_required"] = json!(running(svc));
    Ok(v)
}

/// `PUT /worldsettings` with `{"values": {key: value, …}}`: several typed
/// updates in one write. All or nothing: one invalid value saves none.
pub(super) async fn set_many(s: &AppState, svc: &Arc<Instance>, b: &Value) -> Result<Value> {
    let values = b
        .get("values")
        .and_then(Value::as_object)
        .filter(|m| !m.is_empty())
        .ok_or_else(|| ApiError::bad("'values' must be a non-empty object"))?;
    let _lock = s.edits.lock().await;
    let mut doc = read_doc(svc);
    let mut errors = Vec::new();
    for (key, value) in values {
        if let Err(e) = doc.set(key, value) {
            errors.push(e.to_string());
        }
    }
    if !errors.is_empty() {
        return Err(ApiError::bad(format!(
            "Nothing saved: {}",
            errors.join("; ")
        )));
    }
    atomic_write_shared(
        &svc.paths.palworld_settings_path(),
        doc.to_ini_text().as_bytes(),
    )
    .await?;
    let n = values.len();
    let mut v = success(format!(
        "{n} setting{} saved",
        if n == 1 { "" } else { "s" }
    ));
    v["restart_required"] = json!(running(svc));
    Ok(v)
}

/// `GET /engine`: typed known keys + raw passthrough of the rest.
pub(super) async fn engine_list(s: &AppState, svc: &Arc<Instance>) -> Result<Value> {
    let _lock = s.edits.lock().await;
    let ini = read_engine(svc);
    Ok(json!({
        "file": "Engine.ini",
        "exists": svc.paths.engine_ini_path().is_file(),
        "entries": ini.describe(),
        "raw": ini.to_text(),
        "running": running(svc),
    }))
}

pub(super) async fn engine_raw(s: &AppState, svc: &Arc<Instance>) -> Result<String> {
    let _lock = s.edits.lock().await;
    Ok(tokio::fs::read_to_string(svc.paths.engine_ini_path())
        .await
        .unwrap_or_else(|_| EngineIni::defaults().to_text()))
}

/// `PUT /engine/raw`
pub(super) async fn engine_save_raw(s: &AppState, svc: &Arc<Instance>, b: &Value) -> Result<Value> {
    let text = value_string(b, "text")?;
    // Parse once so garbage is refused before it lands on disk; the parsed
    // form is written back so the file stays canonical.
    let ini = EngineIni::parse(text);
    let _lock = s.edits.lock().await;
    atomic_write_shared(&svc.paths.engine_ini_path(), ini.to_text().as_bytes()).await?;
    let mut v = success("Engine.ini saved");
    v["restart_required"] = json!(running(svc));
    Ok(v)
}

/// `PUT /engine` with `{section, key, value}`, plus `index` to address one
/// line of a repeated key.
pub(super) async fn engine_set(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Value> {
    let section = q
        .get("section")
        .map(String::as_str)
        .or_else(|| b["section"].as_str())
        .ok_or_else(|| ApiError::bad("'section' is required"))?;
    let key = q
        .get("key")
        .map(String::as_str)
        .or_else(|| b["key"].as_str())
        .ok_or_else(|| ApiError::bad("'key' is required"))?;
    let value = b
        .get("value")
        .cloned()
        .ok_or_else(|| ApiError::bad("'value' is required"))?;
    let index = match &b["index"] {
        Value::Null => None,
        v => Some(
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| ApiError::bad("'index' must be a non-negative integer"))?,
        ),
    };
    let _lock = s.edits.lock().await;
    let mut ini = read_engine(svc);
    match index {
        Some(n) => ini.set_nth(section, key, n, &value),
        None => ini.set(section, key, &value),
    }
    .map_err(|e| ApiError::bad(e.to_string()))?;
    atomic_write_shared(&svc.paths.engine_ini_path(), ini.to_text().as_bytes()).await?;
    let mut v = success(format!("{section}/{key} updated"));
    v["restart_required"] = json!(running(svc));
    Ok(v)
}
