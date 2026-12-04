//! Save-world listing: what exists under `Pal/Saved/SaveGames/` and which
//! world the server currently loads.
use omnipal_core::error::{ApiError, Result};
use omnipal_server::{instances::Instance, palworld::saves};
use serde_json::{Value, json};
use std::sync::Arc;

/// One save archive; worlds live in zips large enough to deserve their own cap.
const MAX_SAVE_UPLOAD_BYTES: u64 = 1024 * 1024 * 1024;

/// `POST /saves/import` (multipart zip): install an uploaded world into the
/// instance, detecting the GUID from the archive's GameUserSettings.ini or
/// its SaveGames/0/<guid>/ folder.
pub(super) async fn import_world(
    svc: &Arc<Instance>,
    multipart: axum::extract::Multipart,
) -> std::result::Result<Value, ApiError> {
    use super::helpers::read_upload_field;
    let (filename, bytes) =
        read_upload_field(multipart, MAX_SAVE_UPLOAD_BYTES, "Save archive").await?;
    let _ = filename;
    let server_dir = svc.paths.server.clone();
    let report = tokio::task::spawn_blocking(move || saves::import_zip(&server_dir, &bytes))
        .await
        .map_err(|e| ApiError::bad(format!("import task failed: {e}")))?
        .map_err(|e| ApiError::bad(e.to_string()))?;
    Ok(json!({
        "guid": report.guid,
        "world_files": report.world_files,
        "level_sav_bytes": report.level_sav_bytes,
        "installed_config": report.installed_config,
    }))
}

/// `GET /saves`
pub(super) async fn list(svc: &Arc<Instance>) -> Result<Value> {
    let worlds = tokio::task::spawn_blocking({
        let dir = svc.paths.save_games_dir();
        move || saves::list_worlds(&dir)
    })
    .await
    .map_err(|e| anyhow::anyhow!("serialize: {e}"))?;
    let active = saves::active_world(&svc.paths.server);
    Ok(json!({
        "worlds": serde_json::to_value(&worlds).map_err(|e| anyhow::anyhow!("serialize: {e}"))?,
        "active": active,
        "save_games_dir": "SaveGames",
    }))
}
