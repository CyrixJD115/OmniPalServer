//! Backup endpoints: the game's own snapshots (list / export / restore),
//! panel archives (list / create / restore / delete / download), settings,
//! scheduler, and hook testing. One save tree per instance (no world param).
use axum::{
    body::Body,
    http::{Method, header},
    response::{IntoResponse, Response},
};
use omnipal_core::error::{ApiError, Result};
use omnipal_core::files::safe_path;
use omnipal_server::{
    backups::{BackupRequest, Hook, Hooks, NativeExportRequest, RestoreOptions},
    instances::Instance,
};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path as FsPath, sync::Arc};
use tokio_util::io::ReaderStream;

use super::helpers::{data_response, success, value_string};
use super::state::AppState;
use crate::auth::User;

/// Editing an instance's backup schedule and hooks: its configurers, or
/// holders of the legacy SETTINGS_EDIT capability on it.
async fn require_backup_settings(s: &AppState, u: &User, svc: &Arc<Instance>) -> Result<()> {
    if s.require_for(u, "INSTANCES_CONFIGURE", svc).await.is_ok() {
        return Ok(());
    }
    s.require_for(u, "SETTINGS_EDIT", svc).await
}

/// The `command` hook values of a `pre_post` section, in order; `None` when
/// the section names no hook lists at all (the edit leaves hooks alone).
fn command_hooks(pre_post: &Value) -> Option<Vec<String>> {
    let lists: Vec<&Value> = ["before", "after"]
        .iter()
        .filter_map(|k| pre_post.get(*k))
        .collect();
    if lists.is_empty() {
        return None;
    }
    Some(
        lists
            .iter()
            .flat_map(|l| l.as_array().cloned().unwrap_or_default())
            .filter(|h| h["type"] == "command")
            .map(|h| {
                h["value"]
                    .as_str()
                    .map_or_else(|| h["value"].to_string(), String::from)
            })
            .collect(),
    )
}

/// Take the per-instance operation lock a long-running backup job needs, or
/// explain that something else is already running.
pub(super) fn operation_lock(svc: &Arc<Instance>) -> Result<tokio::sync::OwnedMutexGuard<()>> {
    svc.operations.clone().try_lock_owned().map_err(|_| {
        ApiError::conflict("A server operation or backup is already running on this instance")
    })
}

fn restore_options(b: &Value) -> Result<RestoreOptions> {
    serde_json::from_value(b.clone()).map_err(|_| {
        ApiError::bad("Invalid restore request: check start_after and the restore flags")
    })
}

pub(super) async fn backups(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    m: &Method,
    p: &[&str],
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Response> {
    let read = m == Method::GET;
    let create = m == Method::POST;
    let write = m == Method::PUT;
    let data = match p {
        ["backups"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            let backups = svc.backups.list(false).await?;
            json!({"total":backups.len(),"backups":backups})
        }
        ["backups", "trash"] if *m == Method::DELETE => {
            s.require_for(u, "BACKUPS_DELETE", svc).await?;
            let (files, bytes) = svc.backups.purge_trash(None).await?;
            json!({"success": true, "files": files, "bytes": bytes,
                   "message": format!("Permanently deleted {files} backup(s), freed {} MB", bytes / (1024 * 1024))})
        }
        ["backups", filename, "verify"] if create => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            svc.backups.verify(filename).await?
        }
        ["backups", "trash"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            json!(svc.backups.list(true).await?)
        }
        ["backups", "create"] if create => {
            s.require_for(u, "BACKUPS_CREATE", svc).await?;
            let r: BackupRequest = serde_json::from_value(b.clone()).map_err(|e| {
                tracing::debug!(%e, "invalid backup request body");
                ApiError::bad("Invalid backup request: check tag, compression and flags")
            })?;
            let lock = operation_lock(svc)?;
            let service = svc.backups.clone();
            tokio::spawn(async move {
                let _lock = lock;
                service.run(r).await
            })
            .await
            .map_err(anyhow::Error::from)??
        }
        // ---- The game's own snapshots ----
        ["backups", "native"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            svc.backups.native_list().await?
        }
        ["backups", "native", "export"] if create => {
            s.require_for(u, "BACKUPS_CREATE", svc).await?;
            let r: NativeExportRequest = serde_json::from_value(b.clone()).map_err(|e| {
                tracing::debug!(%e, "invalid native export body");
                ApiError::bad("Invalid export request: check id, compression and flags")
            })?;
            let lock = operation_lock(svc)?;
            let service = svc.backups.clone();
            tokio::spawn(async move {
                let _lock = lock;
                service.export_native(r).await
            })
            .await
            .map_err(anyhow::Error::from)??
        }
        ["backups", "native", "restore"] if create => {
            s.require_for(u, "BACKUPS_RESTORE", svc).await?;
            let opts = restore_options(b)?;
            let id = value_string(b, "id")?.to_owned();
            let lock = operation_lock(svc)?;
            let service = svc.backups.clone();
            tokio::spawn(async move {
                let _lock = lock;
                service.restore_native(&id, opts).await
            })
            .await
            .map_err(anyhow::Error::from)??;
            success(if opts.start_after {
                "Palworld backup restored and the server is starting."
            } else {
                "Palworld backup restored. The server was stopped; start it when ready."
            })
        }
        ["backups", "restore", filename] if create => {
            s.require_for(u, "BACKUPS_RESTORE", svc).await?;
            svc.backups.move_trash(filename, true).await?;
            success(format!("Restored {filename} to the backup list"))
        }
        ["backups", filename] if *m == Method::DELETE => {
            s.require_for(u, "BACKUPS_DELETE", svc).await?;
            svc.backups.move_trash(filename, false).await?;
            success(format!("Moved {filename} to trash"))
        }
        ["backups", filename, "restore"] if create => {
            s.require_for(u, "BACKUPS_RESTORE", svc).await?;
            let opts = restore_options(b)?;
            let lock = operation_lock(svc)?;
            let service = svc.backups.clone();
            let filename = filename.to_string();
            let message = if opts.start_after {
                format!("Save restored from '{filename}' and the server is starting.")
            } else {
                format!(
                    "Save restored from '{filename}'. The server was stopped; start it when ready."
                )
            };
            tokio::spawn(async move {
                let _lock = lock;
                service.restore(&filename, opts).await
            })
            .await
            .map_err(anyhow::Error::from)??;
            success(message)
        }
        ["backups", filename, "download"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            let path = svc.backups.path(filename, false).await?;
            let file = tokio::fs::File::open(path).await?;
            let size = file.metadata().await?.len();
            let encoded: String = filename
                .bytes()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || b"-._".contains(&c) {
                        (c as char).to_string()
                    } else {
                        format!("%{c:02X}")
                    }
                })
                .collect();
            return Ok((
                [
                    (header::CONTENT_TYPE, "application/gzip".to_string()),
                    (header::CONTENT_LENGTH, size.to_string()),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename*=UTF-8''{encoded}"),
                    ),
                ],
                Body::from_stream(ReaderStream::new(file)),
            )
                .into_response());
        }
        ["backups", "settings"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            svc.backups.settings()
        }
        ["backups", "settings"] if write => {
            require_backup_settings(s, u, svc).await?;
            // Command hooks run a shell inside the panel container, which
            // drives the Docker daemon: host-level power. Only a panel owner
            // may add or change them; anyone else's edit must carry the
            // existing command hooks through unchanged.
            if command_hooks(&b["pre_post"]).is_some_and(|new| {
                new != command_hooks(&svc.backups.settings()["pre_post"]).unwrap_or_default()
            }) && !s.auth.is_owner(u).await
            {
                return Err(ApiError::forbidden(
                    "Only a panel owner may add or change backup command hooks",
                ));
            }
            svc.backups.update_settings(b.clone()).await?;
            success("Backup settings saved")
        }
        ["backups", "scheduler"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            svc.backups.scheduler_status()
        }
        ["backups", "scheduler"] if write => {
            require_backup_settings(s, u, svc).await?;
            svc.backups.update_settings(json!({"auto":b})).await?;
            success("Backup scheduler updated")
        }
        ["backups", "test-command"] if create => {
            s.require_for(u, "BACKUPS_CREATE", svc).await?;
            let h: Hook = serde_json::from_value(b["entry"].clone()).map_err(|e| {
                tracing::debug!(%e, "invalid hook entry body");
                ApiError::bad("Invalid hook entry: { type, value } expected")
            })?;
            Hooks {
                before: vec![h.clone()],
                after: vec![],
            }
            .validate()?;
            let text = h
                .value
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| h.value.to_string());
            match h.r#type.as_str() {
                "announce" => {
                    s.require_for(u, "CONSOLE_SEND", svc).await?;
                    svc.rest
                        .announce(&text)
                        .await
                        .map_err(|e| ApiError::conflict(e.to_string()))?;
                    json!({"kind":"announce","output":format!("Announced in-game: {text}"),"exit_code":0})
                }
                "comment" => json!({"kind":"comment","output":"Comment (ignored)","exit_code":0}),
                "wait" => {
                    json!({"kind":"wait","output":format!("Wait directive: {text}s (not executed in test)"),"exit_code":0})
                }
                "command" => {
                    if !s.auth.is_owner(u).await {
                        return Err(ApiError::forbidden(
                            "Only a panel owner may run backup command hooks",
                        ));
                    }
                    match svc.backups.shell(&text, "test", 10).await {
                        Ok((code, output)) => {
                            json!({"kind":"command","output":output,"exit_code":code})
                        }
                        Err(e) => json!({"kind":"command","output":e.to_string(),"exit_code":-1}),
                    }
                }
                _ => return Err(ApiError::bad("Invalid hook type")),
            }
        }
        ["backups", "folders"] if read => {
            s.require_for(u, "BACKUPS_VIEW", svc).await?;
            let base = q.get("base").map(String::as_str).unwrap_or("");
            let root = &svc.paths.backups;
            let path = if base.is_empty() {
                tokio::fs::canonicalize(root).await?
            } else {
                safe_path(root, FsPath::new(base)).await?
            };
            let mut result = Vec::new();
            for name in omnipal_core::files::dirs(&path).await? {
                if name.starts_with('.') {
                    continue;
                }
                result.push(json!({"name":name,"path":FsPath::new(base).join(&name)}));
            }
            json!({"base":base,"dirs":result})
        }
        _ => return Err(ApiError::missing("Endpoint not found")),
    };
    Ok(data_response(data))
}
