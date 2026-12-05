//! Instance-scoped file explorer: confined list/download/upload/edit/mkdir/
//! rename/delete over TWO views of the instance directory:
//!
//! - `?root=game` — the SERVER FILES: `instances/<id>/game/`, which is the
//!   whole of `/palworld` in the game container. One tree, laid out exactly
//!   like a bare-metal dedicated server (`Pal/Saved/SaveGames`,
//!   `Pal/Binaries/Win64` with UE4SS and PalDefender, `Mods/`,
//!   `LogicMods/`, `steamapps/`, …). What is listed here is what the game
//!   sees, running or stopped.
//! - default (`root` absent) — the PANEL FILES: `instances/<id>/` minus
//!   `game/` (backups, console journals, panel state). The `game/` subtree
//!   is only reachable through the server-files view, so one file never has
//!   two explorer paths.
//!
//! SECURITY: every operation resolves through the ONE shared confinement
//! helper `omnipal_core::files::safe_path` — absolute paths, `..` segments,
//! and symlinks (which could bridge outside the root) are all rejected
//! there. Upload names go through `sanitize_filename`. Files the panel
//! manages through dedicated APIs (instance settings, whitelist, player and
//! ban ledgers) are unreachable through the explorer in any direction,
//! including as part of a recursive delete of an ancestor.
use axum::{
    body::Body,
    extract::Multipart,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use omnipal_core::{
    error::{ApiError, Result},
    files::{atomic_write, atomic_write_shared, safe_path, sanitize_filename},
};
use omnipal_server::instances::Instance;
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path as FsPath, path::PathBuf, sync::Arc};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use super::helpers::{data_response, read_upload_field, success};
use super::state::AppState;
use crate::auth::User;

/// Per-listing entry cap so a directory with a million files cannot stall
/// the API; `truncated` tells the client the listing is partial.
pub(super) const MAX_LIST_ENTRIES: usize = 2000;
/// Hard upload cap for one explorer file.
pub(super) const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
/// Panel-managed files the explorer must never read, write, move, or delete
/// (directly or inside a recursive delete of an ancestor). Relative to the
/// instance root, `/`-separated.
const PROTECTED: [&str; 5] = [
    "server_settings.yaml",
    "backup_settings.yaml",
    "whitelist.yaml",
    "players.json",
    "bans.yaml",
];
/// The instance-root entry that IS the server-files view.
const GAME_DIR: &str = "game";

/// Which tree an explorer request addresses: the panel's own files
/// (default) or the server install (`?root=game`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    Panel,
    Game,
}

fn parse_root(q: &HashMap<String, String>) -> Root {
    match q.get("root").map(String::as_str) {
        Some("game") => Root::Game,
        _ => Root::Panel,
    }
}

fn root_name(root: Root) -> &'static str {
    match root {
        Root::Panel => "panel",
        Root::Game => "game",
    }
}

/// The directory a root's relative paths resolve against.
fn root_dir(svc: &Instance, root: Root) -> PathBuf {
    match root {
        Root::Panel => svc.paths.root.clone(),
        Root::Game => svc.paths.game.clone(),
    }
}

/// Refuse a path that would touch a panel-managed file directly or as part
/// of an ancestor (panel root only), or reach the server install through
/// the panel view. An empty relative path (the root itself) matches too.
fn guard(root: Root, rel: &str) -> Result<()> {
    if root == Root::Game {
        return Ok(());
    }
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_matches('/');
    for p in PROTECTED {
        if norm.is_empty() || norm == p || p.starts_with(&format!("{norm}/")) {
            return Err(ApiError::forbidden(
                "That path is managed by a dedicated panel API and cannot be touched here",
            ));
        }
    }
    if norm == GAME_DIR || norm.starts_with(&format!("{GAME_DIR}/")) {
        return Err(ApiError::bad(
            "Server files are browsed in the Server files view (root=game)",
        ));
    }
    Ok(())
}

/// Confine `rel` under the root's directory.
async fn confine(svc: &Instance, root: Root, rel: &str) -> Result<PathBuf> {
    safe_path(&root_dir(svc, root), FsPath::new(rel)).await
}

/// The game reads the whole install at boot: changes there take effect on
/// the next start. Panel files never need one.
fn restart_hint(root: Root) -> bool {
    root == Root::Game
}

/// Write one file: the server tree keeps the game's normal permissions,
/// panel files stay private.
async fn write_file(root: Root, target: &FsPath, bytes: &[u8]) -> anyhow::Result<()> {
    match root {
        Root::Game => atomic_write_shared(target, bytes).await,
        Root::Panel => atomic_write(target, bytes).await,
    }
}

async fn exists(p: &FsPath) -> Result<bool> {
    Ok(tokio::fs::try_exists(p)
        .await
        .map_err(anyhow::Error::from)?)
}

fn modified_secs(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// GET /instances/{id}/files?path=... — one directory listing, dirs first,
/// names ascending, capped at [`MAX_LIST_ENTRIES`] with a `truncated` flag.
/// `?root=game` lists the server install instead of the panel files.
pub(super) async fn list(
    _s: &AppState,
    svc: &Instance,
    q: &HashMap<String, String>,
) -> Result<Value> {
    let rel = q.get("path").map(String::as_str).unwrap_or("");
    let root = parse_root(q);
    if !rel.is_empty() {
        guard(root, rel)?;
    }
    let dir = confine(svc, root, rel).await?;
    if !exists(&dir).await? {
        return Err(ApiError::missing("Directory not found"));
    }
    if !tokio::fs::metadata(&dir).await?.is_dir() {
        return Err(ApiError::bad("Not a directory"));
    }
    let hide_game = root == Root::Panel && rel.trim_matches('/').is_empty();
    let mut entries = Vec::new();
    let mut read = tokio::fs::read_dir(&dir).await?;
    let mut truncated = false;
    while let Some(entry) = read.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if hide_game && name == GAME_DIR {
            continue;
        }
        if entries.len() >= MAX_LIST_ENTRIES {
            truncated = true;
            break;
        }
        // Do not follow symlinks: they are forbidden for every other
        // operation, so present them inertly (never as a navigable dir).
        let m = entry.metadata().await?;
        entries.push((m.is_dir(), name, m.len(), modified_secs(&m)));
    }
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    Ok(json!({
        "path": rel,
        "root": root_name(root),
        "entries": entries.iter().map(|(is_dir, name, size, modified)| json!({
            "name": name,
            "is_dir": is_dir,
            "size": size,
            "modified": modified,
        })).collect::<Vec<_>>(),
        "truncated": truncated,
    }))
}

/// GET /instances/{id}/files/raw?path=... — stream one file out as a
/// download. Protected files are refused like every other operation.
pub(super) async fn raw_download(
    _s: &AppState,
    svc: &Instance,
    q: &HashMap<String, String>,
) -> Result<Response> {
    let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
        return Err(ApiError::bad("'path' is required"));
    };
    let root = parse_root(q);
    guard(root, rel)?;
    let target = confine(svc, root, rel).await?;
    let meta = tokio::fs::metadata(&target).await?;
    if !meta.is_file() {
        return Err(ApiError::bad("Not a regular file"));
    }
    let file = tokio::fs::File::open(&target).await?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (header::CONTENT_DISPOSITION, content_disposition(&name)),
            (header::CONTENT_LENGTH, meta.len().to_string()),
        ],
        Body::from_stream(ReaderStream::new(file)),
    )
        .into_response())
}

/// PUT /instances/{id}/files/raw?path=... — save text content to one file
/// (atomic replacement; refuses directories and protected files).
pub(super) async fn raw_save(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Value> {
    let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
        return Err(ApiError::bad("'path' is required"));
    };
    let root = parse_root(q);
    guard(root, rel)?;
    let content = b["content"]
        .as_str()
        .ok_or_else(|| ApiError::bad("'content' must be a string"))?;
    let target = confine(svc, root, rel).await?;
    if exists(&target).await? && tokio::fs::metadata(&target).await?.is_dir() {
        return Err(ApiError::bad("That path is a directory"));
    }
    let _lock = s.edits.lock().await;
    write_file(root, &target, content.as_bytes()).await?;
    let mut v = success(format!("Saved '{rel}'"));
    v["restart_required"] = json!(restart_hint(root));
    Ok(v)
}

/// POST /instances/{id}/files/upload?path=<dir> — multipart upload of one
/// file into a directory. Same sanitization and duplicate rule as plugins.
pub(super) async fn upload(
    s: &AppState,
    svc: &Arc<Instance>,
    u: &User,
    q: &HashMap<String, String>,
    multipart: Multipart,
) -> Result<Response> {
    let dir_rel = q.get("path").map(String::as_str).unwrap_or("");
    let (name, bytes) = read_upload_field(multipart, MAX_UPLOAD_BYTES, "File").await?;
    let clean = sanitize_filename(&name)?;
    let rel = if dir_rel.is_empty() {
        clean.to_owned()
    } else {
        format!(
            "{}/{}",
            dir_rel.replace('\\', "/").trim_end_matches('/'),
            clean
        )
    };
    let root = parse_root(q);
    guard(root, &rel)?;
    let overwrite = matches!(q.get("overwrite").map(String::as_str), Some("1" | "true"));
    let target = confine(svc, root, &rel).await?;
    if !overwrite && exists(&target).await? {
        return Err(ApiError::conflict(format!(
            "'{clean}' already exists in that directory — pass ?overwrite=true to replace it"
        )));
    }
    {
        let _lock = s.edits.lock().await;
        write_file(root, &target, &bytes).await?;
    }
    s.audit(u, "files.upload", &rel, "files").await.ok();
    let mut v = json!({
        "success": true,
        "message": format!("Uploaded '{clean}'"),
        "filename": clean,
    });
    v["restart_required"] = json!(restart_hint(root));
    Ok(data_response(v))
}

/// POST /instances/{id}/files/mkdir?path=... — create a directory (parents
/// included; every component was confined first).
pub(super) async fn mkdir(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
) -> Result<Value> {
    let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
        return Err(ApiError::bad("'path' is required"));
    };
    let root = parse_root(q);
    guard(root, rel)?;
    let target = confine(svc, root, rel).await?;
    if exists(&target).await? {
        return Err(ApiError::conflict(format!("'{rel}' already exists")));
    }
    let _lock = s.edits.lock().await;
    tokio::fs::create_dir_all(&target).await?;
    Ok(success(format!("Created '{rel}'")))
}

/// POST /instances/{id}/files/rename — move {from} to {to} within one
/// tree; both confined, the destination must not exist, and a directory
/// cannot be moved into its own subtree.
pub(super) async fn rename(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Value> {
    let from_rel = value_rel(b, "from")?;
    let to_rel = value_rel(b, "to")?;
    let root = parse_root(q);
    guard(root, &from_rel)?;
    guard(root, &to_rel)?;
    let from = confine(svc, root, &from_rel).await?;
    let to = confine(svc, root, &to_rel).await?;
    if !exists(&from).await? {
        return Err(ApiError::missing("Source not found"));
    }
    if exists(&to).await? {
        return Err(ApiError::conflict(format!("'{to_rel}' already exists")));
    }
    if to.starts_with(&from) {
        return Err(ApiError::bad("Cannot move a directory inside itself"));
    }
    let _lock = s.edits.lock().await;
    if let Some(parent) = to.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::rename(&from, &to).await?;
    let mut v = success(format!("Renamed '{from_rel}' to '{to_rel}'"));
    v["restart_required"] = json!(restart_hint(root));
    Ok(v)
}

/// DELETE /instances/{id}/files?path=... — delete one file or an EMPTY
/// directory. Non-empty directories require `?recursive=true&confirm=true`;
/// anything that would take a panel-managed file with it is refused.
pub(super) async fn delete(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
) -> Result<Value> {
    let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
        return Err(ApiError::bad(
            "'path' is required; the root itself cannot be deleted",
        ));
    };
    let root = parse_root(q);
    guard(root, rel)?;
    let target = confine(svc, root, rel).await?;
    if !exists(&target).await? {
        return Err(ApiError::missing("Path not found"));
    }
    let meta = tokio::fs::symlink_metadata(&target).await?;
    if meta.is_symlink() {
        // safe_path already refuses symlinks; belt-and-braces for the window
        // between check and remove.
        return Err(ApiError::bad("Symlinks are not allowed"));
    }
    let _lock = s.edits.lock().await;
    if meta.is_dir() {
        let mut read = tokio::fs::read_dir(&target).await?;
        let empty = read.next_entry().await?.is_none();
        if !empty {
            let explicit = q.get("recursive").map(String::as_str) == Some("true")
                && q.get("confirm").map(String::as_str) == Some("true");
            if !explicit {
                return Err(ApiError::bad(
                    "Directory is not empty — pass ?recursive=true&confirm=true to delete it with all contents",
                ));
            }
            tokio::fs::remove_dir_all(&target).await?;
        } else {
            tokio::fs::remove_dir(&target).await?;
        }
    } else {
        tokio::fs::remove_file(&target).await?;
    }
    let mut v = success(format!("Deleted '{rel}'"));
    v["restart_required"] = json!(restart_hint(root));
    Ok(v)
}

fn value_rel(b: &Value, key: &str) -> Result<String> {
    // Trailing slashes are cosmetic; a LEADING slash stays so safe_path
    // rejects the absolute path outright.
    let rel = b[key]
        .as_str()
        .ok_or_else(|| ApiError::bad(format!("'{key}' must be a string")))?
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_owned();
    if rel.is_empty() {
        return Err(ApiError::bad(format!("'{key}' must name a path")));
    }
    Ok(rel)
}

/// The newest `*.log` file directly inside `dir`, by mtime.
async fn newest_log(dir: &FsPath) -> Result<Option<String>> {
    let mut best: Option<(std::time::SystemTime, String)> = None;
    let mut read = match tokio::fs::read_dir(dir).await {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    while let Some(entry) = read.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".log") {
            continue;
        }
        let m = entry.metadata().await?;
        if !m.is_file() {
            continue;
        }
        let mtime = m.modified().unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, name));
        }
    }
    Ok(best.map(|(_, n)| n))
}

/// GET /instances/{id}/files/tail?path=&bytes=&latest_dir= — the last
/// `bytes` (≤ 256 KiB) of one server file as lossy text. With
/// `latest_dir=<dir>` the newest `*.log` directly inside that directory is
/// tailed instead (PalDefender's Logs/). Server root only: this is what
/// puts UE4SS.log / PalDefender logs on the Console page.
pub(super) async fn tail(
    _s: &AppState,
    svc: &Instance,
    q: &HashMap<String, String>,
) -> Result<Value> {
    if parse_root(q) != Root::Game {
        return Err(ApiError::bad(
            "'root=game' is required — panel files are read through /files/raw",
        ));
    }
    let bytes = q
        .get("bytes")
        .and_then(|b| b.parse::<u64>().ok())
        .unwrap_or(32 * 1024)
        .clamp(64, 256 * 1024);
    let rel = match q.get("latest_dir").filter(|d| !d.is_empty()) {
        Some(dir) => {
            let dir_rel = dir.replace('\\', "/").trim_matches('/').to_owned();
            let abs = confine(svc, Root::Game, &dir_rel).await?;
            let Some(name) = newest_log(&abs).await? else {
                return Err(ApiError::missing("No log files in that directory yet"));
            };
            if dir_rel.is_empty() {
                name
            } else {
                format!("{dir_rel}/{name}")
            }
        }
        None => {
            let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
                return Err(ApiError::bad("'path' (or 'latest_dir') is required"));
            };
            rel.to_owned()
        }
    };
    let target = confine(svc, Root::Game, &rel).await?;
    let meta = match tokio::fs::metadata(&target).await {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::missing("File not found"));
        }
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() {
        return Err(ApiError::bad("Not a regular file"));
    }
    let size = meta.len();
    let mut file = tokio::fs::File::open(&target).await?;
    file.seek(std::io::SeekFrom::Start(size.saturating_sub(bytes)))
        .await?;
    let mut buf = Vec::with_capacity(bytes.min(size) as usize);
    file.take(bytes).read_to_end(&mut buf).await?;
    Ok(json!({
        "root": "game",
        "path": rel,
        "size": size,
        "bytes": bytes,
        "truncated": size > bytes,
        "content": String::from_utf8_lossy(&buf),
    }))
}

/// `Content-Disposition` with an ASCII fallback plus an RFC 5987 encoded
/// form, so any filename survives any browser.
fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii() && c != '"' && c != '\\' && !c.is_control() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut encoded = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_view_cannot_reach_protected_files_or_the_game_tree() {
        assert!(guard(Root::Panel, "").is_err());
        assert!(guard(Root::Panel, "whitelist.yaml").is_err());
        assert!(guard(Root::Panel, "game").is_err());
        assert!(guard(Root::Panel, "game/Pal/Saved").is_err());
        assert!(guard(Root::Panel, "backups/a.tar.zst").is_ok());
        assert!(guard(Root::Panel, "gamelog.txt").is_ok());
        // The server view has no panel-managed files in it.
        assert!(guard(Root::Game, "Pal/Saved/SaveGames").is_ok());
        assert!(guard(Root::Game, "").is_ok());
    }
}
