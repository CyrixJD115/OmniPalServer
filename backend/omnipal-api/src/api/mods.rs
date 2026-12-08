//! Mod endpoints: UE4SS script mods (`Win64/Mods/` + `mods.txt`), logic
//! mods (`.pak` in `LogicMods/`), and native/proxy DLL mods (loose in
//! `Pal/Binaries/Win64`, see `palworld::native_mods`).
//! Archive uploads are classified before anything is extracted; see
//! `palworld::ue4ss`.

use omnipal_core::error::{ApiError, Result};
use omnipal_server::{
    instances::Instance,
    palworld::{native_mods, ue4ss},
};
use serde_json::{Value, json};
use std::sync::Arc;

use super::helpers::{read_upload_field, success, value_string};
use super::state::AppState;
use crate::auth::User;

/// Hard cap for one uploaded mod archive (.pak asset mods can be large).
pub(super) const MAX_MOD_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;

fn native_mods(svc: &Instance) -> Vec<Value> {
    native_mods::list(&svc.paths.win64, &svc.paths.native_manifest_path)
        .into_iter()
        .filter_map(|name| {
            let meta = std::fs::metadata(svc.paths.win64.join(&name)).ok()?;
            Some(json!({
                "name": name,
                "is_dir": meta.is_dir(),
                "size_bytes": if meta.is_dir() { 0 } else { meta.len() },
                "modified": meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()),
            }))
        })
        .collect()
}

/// The UE4SS runtime version actually installed (the `.ue4ss-version`
/// marker the container installer writes next to `UE4SS.dll`), or None for
/// pre-marker installs (≤ 3.0.1 era) and instances never started.
fn installed_ue4ss_runtime(svc: &Instance) -> Option<String> {
    let version = std::fs::read_to_string(svc.paths.ue4ss_version_marker()).ok()?;
    let version = version.trim().to_owned();
    (!version.is_empty() && version.len() <= 32).then_some(version)
}

/// `GET /mods`
pub(super) async fn list(svc: &Arc<Instance>) -> Result<Value> {
    let record = svc.record();
    let mods = tokio::task::spawn_blocking({
        let mods_dir = svc.paths.mods.clone();
        move || ue4ss::list_mods(&mods_dir)
    })
    .await
    .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    let logic = ue4ss::list_files(&svc.paths.logicmods, &[".pak"]);
    let runtime_version = installed_ue4ss_runtime(svc);
    Ok(json!({
        "ue4ss": {
            "enabled": record.palworld.enable_ue4ss,
            "version": record.palworld.ue4ss_version,
            // What the server files actually carry (None = unknown/pre-marker).
            "runtime_version": runtime_version,
            "installed": ue4ss::ue4ss_installed(&svc.paths.win64),
            "mods": serde_json::to_value(&mods).map_err(|e| anyhow::anyhow!("serialize: {e}"))?,
        },
        "logic": logic,
        "native": native_mods(svc),
        "proxy_dlls": ue4ss::PROXY_DLLS,
        // True while any container is up: mod changes need a restart then.
        "running": svc.server.snapshot().status.is_live(),
    }))
}

/// `POST /mods/enable` `{name, enabled}` — flips the `mods.txt` line.
pub(super) async fn enable(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let name = value_string(b, "name")?.trim();
    let enabled = b["enabled"]
        .as_bool()
        .ok_or_else(|| ApiError::bad("'enabled' must be a boolean"))?;
    ue4ss::set_enabled(&svc.paths.mods, name, enabled)
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?;
    s.audit(
        u,
        &format!("mods.{}", if enabled { "enable" } else { "disable" }),
        name,
        "mods",
    )
    .await
    .ok();
    let mut v = success(format!(
        "{name} {}",
        if enabled { "enabled" } else { "disabled" }
    ));
    v["restart_required"] = json!(svc.server.snapshot().status.is_live());
    Ok(v)
}

/// `POST /mods/delete` `{kind: script|logic|native, name}`.
pub(super) async fn delete(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    b: &Value,
) -> Result<Value> {
    let kind = value_string(b, "kind")?;
    let name = value_string(b, "name")?.trim();
    omnipal_core::files::component(name).map_err(|e| ApiError::bad(e.message))?;
    let removed = match kind {
        "script" => ue4ss::remove_mod(&svc.paths.mods, name)
            .await
            .map_err(|e| ApiError::bad(e.to_string()))?,
        "logic" => tokio::fs::remove_file(svc.paths.logicmods.join(name))
            .await
            .is_ok(),
        "native" => {
            // Only entries the native-mod rules recognise: Win64 also holds
            // the game's own binaries and the UE4SS core.
            if !native_mods::list(&svc.paths.win64, &svc.paths.native_manifest_path)
                .iter()
                .any(|n| n == name)
            {
                return Err(ApiError::missing("Native mod not found"));
            }
            let path = svc.paths.win64.join(name);
            let removed = if path.is_dir() {
                tokio::fs::remove_dir_all(&path).await.is_ok()
            } else {
                tokio::fs::remove_file(&path).await.is_ok()
            };
            if removed {
                native_mods::forget(&svc.paths.native_manifest_path, name)?;
            }
            removed
        }
        _ => return Err(ApiError::bad("'kind' must be script, logic, or native")),
    };
    if !removed {
        return Err(ApiError::missing("Mod not found"));
    }
    s.audit(u, "mods.delete", &format!("{kind}:{name}"), "mods")
        .await
        .ok();
    let mut v = success(format!("Removed {kind} mod '{name}'"));
    v["restart_required"] = json!(svc.server.snapshot().status.is_live());
    Ok(v)
}

/// `POST /mods/upload` — multipart archive, auto-routed by content.
pub(super) async fn upload(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    multipart: axum::extract::Multipart,
) -> Result<Value> {
    let (filename, bytes) =
        read_upload_field(multipart, MAX_MOD_UPLOAD_BYTES, "Mod archive").await?;
    let clean = omnipal_core::files::sanitize_filename(&filename)?;
    let report = tokio::task::spawn_blocking({
        let (mods, logic, native) = (
            svc.paths.mods.clone(),
            svc.paths.logicmods.clone(),
            svc.paths.win64.clone(),
        );
        let clean = clean.to_owned();
        move || ue4ss::install_archive(&mods, &logic, &native, &clean, bytes)
    })
    .await
    .map_err(|e| anyhow::anyhow!("serialize: {e}"))?
    .map_err(|e| ApiError::bad(format!("{e:#}")))?;
    if report["kind"] == "native" {
        let names = report["top_level"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_owned));
        native_mods::record(&svc.paths.native_manifest_path, names)?;
    }
    s.audit(
        u,
        "mods.upload",
        &format!("{}:{}", report["kind"].as_str().unwrap_or(""), clean),
        "mods",
    )
    .await
    .ok();
    let mut v = json!({"success": true, "message": format!("Installed {} mod from {clean}", report["kind"].as_str().unwrap_or(""))});
    v["report"] = report;
    v["restart_required"] = json!(svc.server.snapshot().status.is_live());
    Ok(v)
}
