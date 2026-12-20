//! Save worlds: what exists under `Pal/Saved/SaveGames/`, which one the
//! server loads, and adding, naming and switching them.
use omnipal_core::error::{ApiError, Result};
use omnipal_server::{
    instances::Instance,
    palworld::{
        saves,
        worlds::{self, Target},
    },
};
use serde_json::{Value, json};
use std::sync::Arc;

use super::backups::operation_lock;
use super::helpers::{success, value_string};

/// One save archive; worlds live in zips large enough to deserve their own cap.
const MAX_SAVE_UPLOAD_BYTES: u64 = 1024 * 1024 * 1024;

/// Run blocking file work; its errors are the caller's to read.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|e| ApiError::bad(format!("{e:#}")))
}

/// `POST /saves/import` (multipart zip): add an uploaded world to the list,
/// detecting the GUID from the archive's GameUserSettings.ini or its
/// SaveGames/0/<guid>/ folder. The active world stays the active one. When
/// the GUID is taken, nothing is written unless `replace` is set, and the
/// answer carries `exists: true`.
pub(super) async fn import_world(
    svc: &Arc<Instance>,
    multipart: axum::extract::Multipart,
    replace: bool,
) -> Result<Value> {
    use super::helpers::read_upload_field;
    let (_, bytes) = read_upload_field(multipart, MAX_SAVE_UPLOAD_BYTES, "Save archive").await?;
    let upload = Arc::new(blocking(move || saves::read_zip(&bytes)).await?);
    let lock = replace.then(|| operation_lock(svc)).transpose()?;
    let service = svc.backups.clone();
    let job = upload.clone();
    let written = tokio::spawn(async move {
        let _lock = lock;
        service.import_world(job, replace).await
    })
    .await
    .map_err(anyhow::Error::from)??;
    let guid = &upload.guid;
    let label = {
        let (paths, id) = (svc.paths.clone(), guid.clone());
        blocking(move || Ok(worlds::label(&paths, &id))).await?
    };
    Ok(match written {
        Some(files) => json!({
            "success": true,
            "message": format!("World {guid} added ({files} files). Switch to it when you are ready"),
            "guid": guid,
            "label": label,
            "world_files": files,
            "level_sav_bytes": upload.level_sav_bytes,
        }),
        None => json!({
            "success": false,
            "exists": true,
            "message": format!("A world with the id {guid} already exists; nothing was changed"),
            "guid": guid,
            "label": label,
        }),
    })
}

/// `GET /saves`
pub(super) async fn list(svc: &Arc<Instance>) -> Result<Value> {
    let paths = svc.paths.clone();
    let view = blocking(move || worlds::view(&paths)).await?;
    Ok(json!({
        "worlds": view.worlds,
        "active": view.active,
        "save_games_dir": "SaveGames",
    }))
}

/// `PUT /saves/{id}` with `{name}`; an empty name removes it.
pub(super) async fn rename(svc: &Arc<Instance>, id: &str, b: &Value) -> Result<Value> {
    let name = b["name"]
        .as_str()
        .ok_or_else(|| ApiError::bad("'name' is required"))?
        .to_owned();
    let (paths, id) = (svc.paths.clone(), id.to_owned());
    blocking(move || worlds::rename(&paths, &id, &name)).await?;
    Ok(success("World name saved"))
}

/// `POST /saves/switch` with `{id, start_after?}`.
pub(super) async fn switch(svc: &Arc<Instance>, b: &Value) -> Result<Value> {
    let id = value_string(b, "id")?.to_owned();
    run_switch(svc, Target::Existing(id), b, "World switched").await
}

/// `POST /saves/create` with `{name, start_after?}`: a new world, made the
/// active one. The game creates its files on the next start.
pub(super) async fn create(svc: &Arc<Instance>, b: &Value) -> Result<Value> {
    let name = worlds::clean_name(b["name"].as_str().unwrap_or_default())
        .map_err(|e| ApiError::bad(e.to_string()))?;
    let target = Target::New {
        id: worlds::mint_id(),
        name,
    };
    run_switch(svc, target, b, "New world set up").await
}

async fn run_switch(svc: &Arc<Instance>, target: Target, b: &Value, done: &str) -> Result<Value> {
    let start_after = match &b["start_after"] {
        Value::Null => None,
        v => Some(
            v.as_bool()
                .ok_or_else(|| ApiError::bad("'start_after' must be true or false"))?,
        ),
    };
    let lock = operation_lock(svc)?;
    let service = svc.backups.clone();
    // Detached from the request: a closed tab must not stop it halfway.
    let started = tokio::spawn(async move {
        let _lock = lock;
        service.switch_world(target, start_after).await
    })
    .await
    .map_err(anyhow::Error::from)??;
    Ok(success(if started {
        format!("{done}. The server is starting")
    } else {
        format!("{done}. It loads when you start the server")
    }))
}
