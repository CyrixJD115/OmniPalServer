//! Instance-scoped file explorer: confined list/download/upload/edit/mkdir/
//! rename/delete over TWO trees — the panel-owned instance data tree
//! (`instances/<id>/`: the `Pal/Saved` bind mount, UE4SS `Mods/`,
//! `LogicMods/`, `nativemods/`, backups, and the Steam `steamapps/` manifest
//! dir) and, with `?root=game`, the instance's GAME VOLUME
//! (`omnipal-<id>-game`, mounted at `/palworld` in the game container),
//! where the UE4SS core, PalDefender's config tree, and every
//! Win64-level binary live. Game-root operations run through the Docker
//! CLI via `omnipal_server::docker_files` (exec into the running
//! container, or a short-lived helper when it is stopped) — the panel
//! container cannot open the volume's host path directly.
//!
//! SECURITY: every panel-tree operation resolves through the ONE shared
//! confinement helper `omnipal_core::files::safe_path` — absolute paths,
//! `..` segments, and symlinks (which could bridge outside the root) are
//! all rejected there. Game-tree paths go through
//! `docker_files::validate_rel` (same traversal rules) into fixed `sh -c`
//! templates, so no client byte ever reaches a shell. Upload names go
//! through `sanitize_filename`. Files the panel manages through dedicated
//! APIs (instance settings, whitelist, player and ban ledgers) are
//! unreachable through the explorer in any direction, including as part of
//! a recursive delete of an ancestor.
use axum::{
    body::Body,
    extract::Multipart,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::stream::unfold;
use omnipal_core::{
    error::{ApiError, Result},
    files::{atomic_write, safe_path, sanitize_filename},
};
use omnipal_server::{docker_files, instances::Instance};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path as FsPath, path::PathBuf, sync::Arc};
use tokio_util::io::ReaderStream;

use super::helpers::{data_response, read_upload_field, success};
use super::state::AppState;
use crate::auth::User;

/// Per-listing entry cap so a directory with a million files cannot stall
/// the API; `truncated` tells the client the listing is partial.
pub(super) const MAX_LIST_ENTRIES: usize = 2000;
/// Hard upload cap for one explorer file.
pub(super) const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
/// Directories the running game server / UE4SS cache at boot; writes under
/// them need a restart to take effect, so mutations there carry the hint.
const RESTART_DIRS: [&str; 4] = ["server", "mods", "logicmods", "nativemods"];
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

/// The directory every explorer path resolves against: `instances/<id>/`.
fn instance_root(svc: &Instance) -> PathBuf {
    svc.paths.root.clone()
}

async fn confine(svc: &Instance, rel: &str) -> Result<PathBuf> {
    safe_path(&instance_root(svc), FsPath::new(rel)).await
}

/// Which tree an explorer request addresses: the panel-owned instance
/// directory (default) or the game volume (`?root=game`).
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

/// Resolve the Docker file backend for this instance's game volume
/// (exec into the running container, helper container otherwise).
async fn game_backend(s: &AppState, svc: &Instance) -> Result<docker_files::GameBackend> {
    Ok(docker_files::GameBackend::resolve(&s.config, &svc.record()).await)
}

/// Validate a game-root relative path and join it under the backend's
/// in-container root. An empty path is the volume root itself.
fn game_target(backend: &docker_files::GameBackend, rel: &str) -> Result<String> {
    Ok(backend.target(&docker_files::validate_rel(rel)?))
}

/// Run one fixed `sh -c` template against the game volume. `?` converts
/// transport failures (docker spawn/timeout) into a 500; exit codes are
/// mapped by the caller through [`docker_files::exit_to_api`].
async fn game_shell(
    backend: &docker_files::GameBackend,
    template: &str,
    args: &[&str],
) -> Result<docker_files::RunOutput> {
    Ok(backend.run(backend.shell_argv(template, args)).await?)
}

/// Refuse operations that would touch a panel-managed file directly or
/// inside a recursive delete/rename of an ancestor directory. An empty
/// relative path (the root itself) matches too.
fn protected_conflict(rel: &str) -> Result<()> {
    let norm = rel.replace('\\', "/");
    for p in PROTECTED {
        if norm.is_empty() || norm == p || p.starts_with(&format!("{norm}/")) {
            return Err(ApiError::forbidden(
                "That path is managed by a dedicated panel API and cannot be touched here",
            ));
        }
    }
    Ok(())
}

/// True when the target lands under a directory the running container
/// caches at boot — the restart hint for the UI.
fn touches_game_data(svc: &Instance, target: &FsPath) -> bool {
    let Ok(rel) = target.strip_prefix(instance_root(svc)) else {
        return false;
    };
    match rel.components().next() {
        Some(c) => RESTART_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref()),
        None => false,
    }
}

fn restart_hint(svc: &Instance, target: &FsPath) -> bool {
    touches_game_data(svc, target)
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
/// `?root=game` lists the game volume instead of the panel tree.
pub(super) async fn list(
    s: &AppState,
    svc: &Instance,
    q: &HashMap<String, String>,
) -> Result<Value> {
    let rel = q.get("path").map(String::as_str).unwrap_or("");
    let root = parse_root(q);
    let (entries, truncated) = match root {
        Root::Panel => {
            let dir = confine(svc, rel).await?;
            if !tokio::fs::try_exists(&dir)
                .await
                .map_err(anyhow::Error::from)?
            {
                return Err(ApiError::missing("Directory not found"));
            }
            let meta = tokio::fs::metadata(&dir).await?;
            if !meta.is_dir() {
                return Err(ApiError::bad("Not a directory"));
            }
            let mut entries = Vec::new();
            let mut read = tokio::fs::read_dir(&dir).await?;
            let mut truncated = false;
            while let Some(entry) = read.next_entry().await? {
                if entries.len() >= MAX_LIST_ENTRIES {
                    truncated = true;
                    break;
                }
                // Do not follow symlinks: they are forbidden for every other
                // operation, so present them inertly (never as a navigable dir).
                let m = entry.metadata().await?;
                let is_dir = m.is_dir();
                entries.push((
                    is_dir,
                    entry.file_name().to_string_lossy().into_owned(),
                    m.len(),
                    modified_secs(&m),
                ));
            }
            entries.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
            });
            (entries, truncated)
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let target = game_target(&backend, rel)?;
            let out = game_shell(&backend, docker_files::templates::LIST, &[&target]).await?;
            if out.code != 0 {
                return Err(match out.code {
                    docker_files::code::NOT_FOUND => ApiError::missing("Directory not found"),
                    docker_files::code::NOT_DIR => ApiError::bad("Not a directory"),
                    _ => docker_files::exit_to_api(out.code, &out.stderr),
                });
            }
            let mut entries = docker_files::parse_find_listing(&out.stdout);
            // Same shape as the panel tree: dirs first, names ascending.
            entries.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
            });
            let truncated = entries.len() > MAX_LIST_ENTRIES;
            entries.truncate(MAX_LIST_ENTRIES);
            (entries, truncated)
        }
    };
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
    s: &AppState,
    svc: &Instance,
    q: &HashMap<String, String>,
) -> Result<Response> {
    let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
        return Err(ApiError::bad("'path' is required"));
    };
    let root = parse_root(q);
    let (name, body, len) = match root {
        Root::Panel => {
            protected_conflict(rel)?;
            let target = confine(svc, rel).await?;
            let meta = tokio::fs::metadata(&target).await?;
            if !meta.is_file() {
                return Err(ApiError::bad("Not a regular file"));
            }
            let file = tokio::fs::File::open(&target).await?;
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "download".into());
            (
                name,
                Body::from_stream(ReaderStream::new(file)),
                meta.len(),
            )
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let target = game_target(&backend, rel)?;
            // Stat first: the response carries CONTENT_LENGTH, and `cat`
            // errors surface before any body byte was sent.
            let out = game_shell(&backend, docker_files::templates::STAT, &[&target]).await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            let len: u64 = out
                .stdout
                .trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("stat returned a non-numeric size"))?;
            let name = rel.rsplit('/').next().unwrap_or("download").to_owned();
            let mut child = backend
                .spawn(backend.plain_argv("/bin/cat", &["--", &target]))
                .await?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| anyhow::anyhow!("docker cat: stdout unavailable"))?;
            // Stream the child's stdout; the state tuple keeps the child
            // alive so its exit status is checked after the last byte.
            let stream = unfold((child, stdout), |(mut child, mut stdout)| async move {
                use tokio::io::AsyncReadExt;
                let mut buf = vec![0u8; 64 * 1024];
                match stdout.read(&mut buf).await {
                    Ok(0) => match child.wait().await.ok().and_then(|s| s.code()) {
                        Some(0) | None => None,
                        Some(_) => Some((
                            Err(std::io::Error::other("the file vanished mid-download")),
                            (child, stdout),
                        )),
                    },
                    Ok(n) => Some((Ok(axum::body::Bytes::copy_from_slice(&buf[..n])), (child, stdout))),
                    Err(e) => Some((Err(e), (child, stdout))),
                }
            });
            (name, Body::from_stream(stream), len)
        }
    };
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
            (header::CONTENT_DISPOSITION, content_disposition(&name)),
            (header::CONTENT_LENGTH, len.to_string()),
        ],
        body,
    )
        .into_response())
}

/// PUT /instances/{id}/files/raw?path=... — save text content to one file
/// (atomic replacement on the panel tree; refuses directories, protected
/// files, and files the running server holds open). Game-volume saves go
/// through the docker backend's stdin pipe.
pub(super) async fn raw_save(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Value> {
    let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
        return Err(ApiError::bad("'path' is required"));
    };
    protected_conflict(rel)?;
    let content = b["content"]
        .as_str()
        .ok_or_else(|| ApiError::bad("'content' must be a string"))?;
    let root = parse_root(q);
    let restart = match root {
        Root::Panel => {
            let target = confine(svc, rel).await?;
            if tokio::fs::try_exists(&target)
                .await
                .map_err(anyhow::Error::from)?
                && tokio::fs::metadata(&target).await?.is_dir()
            {
                return Err(ApiError::bad("That path is a directory"));
            }
            let _lock = s.edits.lock().await;
            atomic_write(&target, content.as_bytes()).await?;
            restart_hint(svc, &target)
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let target = game_target(&backend, rel)?;
            let out =
                game_shell(&backend, docker_files::templates::PREP_WRITE, &[&target]).await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            let _lock = s.edits.lock().await;
            let out = backend
                .run_stdin(backend.shell_argv(docker_files::templates::WRITE, &[&target]), content.as_bytes())
                .await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            // The game caches every file in this volume at boot.
            true
        }
    };
    let mut v = success(format!("Saved '{rel}'"));
    v["restart_required"] = json!(restart);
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
    protected_conflict(&rel)?;
    let root = parse_root(q);
    let overwrite = matches!(q.get("overwrite").map(String::as_str), Some("1" | "true"));
    let restart = match root {
        Root::Panel => {
            let target = confine(svc, &rel).await?;
            if !overwrite
                && tokio::fs::try_exists(&target)
                    .await
                    .map_err(anyhow::Error::from)?
            {
                return Err(ApiError::conflict(format!(
                    "'{clean}' already exists in that directory — pass ?overwrite=true to replace it"
                )));
            }
            let _lock = s.edits.lock().await;
            atomic_write(&target, &bytes).await?;
            restart_hint(svc, &target)
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let target = game_target(&backend, &rel)?;
            if !overwrite {
                let out =
                    game_shell(&backend, docker_files::templates::NOT_EXISTS, &[&target]).await?;
                if out.code == docker_files::code::EXISTS {
                    return Err(ApiError::conflict(format!(
                        "'{clean}' already exists in that directory — pass ?overwrite=true to replace it"
                    )));
                }
                if out.code != 0 {
                    return Err(docker_files::exit_to_api(out.code, &out.stderr));
                }
            }
            let out =
                game_shell(&backend, docker_files::templates::PREP_WRITE, &[&target]).await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            let _lock = s.edits.lock().await;
            let out = backend
                .run_stdin(
                    backend.shell_argv(docker_files::templates::WRITE, &[&target]),
                    &bytes,
                )
                .await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            // Game binaries/configs are cached at container boot.
            true
        }
    };
    s.audit(u, "files.upload", &rel, "files").await.ok();
    let mut v = json!({
        "success": true,
        "message": format!("Uploaded '{clean}'"),
        "filename": clean,
    });
    v["restart_required"] = json!(restart);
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
    protected_conflict(rel)?;
    match parse_root(q) {
        Root::Panel => {
            let target = confine(svc, rel).await?;
            if tokio::fs::try_exists(&target)
                .await
                .map_err(anyhow::Error::from)?
            {
                return Err(ApiError::conflict(format!("'{rel}' already exists")));
            }
            let _lock = s.edits.lock().await;
            tokio::fs::create_dir_all(&target).await?;
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let target = game_target(&backend, rel)?;
            let out = game_shell(&backend, docker_files::templates::MKDIR, &[&target]).await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
        }
    }
    Ok(success(format!("Created '{rel}'")))
}

/// POST /instances/{id}/files/rename — move {from} to {to}; both confined,
/// the destination must not exist, and a directory cannot be moved into its
/// own subtree.
pub(super) async fn rename(
    s: &AppState,
    svc: &Arc<Instance>,
    q: &HashMap<String, String>,
    b: &Value,
) -> Result<Value> {
    let from_rel = value_rel(b, "from")?;
    let to_rel = value_rel(b, "to")?;
    protected_conflict(&from_rel)?;
    protected_conflict(&to_rel)?;
    let root = parse_root(q);
    let restart = match root {
        Root::Panel => {
            let from = confine(svc, &from_rel).await?;
            let to = confine(svc, &to_rel).await?;
            if !tokio::fs::try_exists(&from)
                .await
                .map_err(anyhow::Error::from)?
            {
                return Err(ApiError::missing("Source not found"));
            }
            if tokio::fs::try_exists(&to)
                .await
                .map_err(anyhow::Error::from)?
            {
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
            restart_hint(svc, &from) || restart_hint(svc, &to)
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let from = game_target(&backend, &from_rel)?;
            let to = game_target(&backend, &to_rel)?;
            // Subtree check on the RELATIVE paths: the destination must not
            // land inside the source.
            if !from_rel.is_empty()
                && (to_rel == from_rel || to_rel.starts_with(&format!("{from_rel}/")))
            {
                return Err(ApiError::bad("Cannot move a directory inside itself"));
            }
            let out =
                game_shell(&backend, docker_files::templates::RENAME, &[&from, &to]).await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            true
        }
    };
    let mut v = success(format!("Renamed '{from_rel}' to '{to_rel}'"));
    v["restart_required"] = json!(restart);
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
            "'path' is required; the instance root itself cannot be deleted",
        ));
    };
    protected_conflict(rel)?;
    let root = parse_root(q);
    let restart = match root {
        Root::Panel => {
            let target = confine(svc, rel).await?;
            if !tokio::fs::try_exists(&target)
                .await
                .map_err(anyhow::Error::from)?
            {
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
            touches_game_data(svc, &target)
        }
        Root::Game => {
            let backend = game_backend(s, svc).await?;
            let target = game_target(&backend, rel)?;
            // Probe first: the template distinguishes file (0), empty dir
            // (9) and non-empty dir (8) without trusting stderr prose.
            let out =
                game_shell(&backend, docker_files::templates::DELETE_PROBE, &[&target]).await?;
            let argv = match out.code {
                docker_files::code::DIR_NOT_EMPTY => {
                    let explicit = q.get("recursive").map(String::as_str) == Some("true")
                        && q.get("confirm").map(String::as_str) == Some("true");
                    if !explicit {
                        return Err(ApiError::bad(
                            "Directory is not empty — pass ?recursive=true&confirm=true to delete it with all contents",
                        ));
                    }
                    backend.plain_argv("/bin/rm", &["-rf", "--", &target])
                }
                docker_files::code::DIR_EMPTY => backend.plain_argv("/bin/rm", &["-rf", "--", &target]),
                0 => backend.plain_argv("/bin/rm", &["-f", "--", &target]),
                _ => return Err(docker_files::exit_to_api(out.code, &out.stderr)),
            };
            let _lock = s.edits.lock().await;
            let out = backend.run(argv).await?;
            if out.code != 0 {
                return Err(docker_files::exit_to_api(out.code, &out.stderr));
            }
            // Win64-level files (UE4SS, PalDefender, game binaries) are
            // loaded at container boot.
            true
        }
    };
    let mut v = success(format!("Deleted '{rel}'"));
    v["restart_required"] = json!(restart);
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

/// GET /instances/{id}/files/tail?path=&bytes=&latest_dir= — the last
/// `bytes` (≤ 256 KiB) of one game-volume file as lossy text. With
/// `latest_dir=<dir>` the newest `*.log` directly inside that directory is
/// tailed instead (PalDefender's Logs/). Game root only: this is what makes
/// UE4SS.log / PalDefender logs visible without host shell access.
pub(super) async fn tail(s: &AppState, svc: &Instance, q: &HashMap<String, String>) -> Result<Value> {
    if parse_root(q) != Root::Game {
        return Err(ApiError::bad(
            "'root=game' is required — panel-tree files are read through /files/raw",
        ));
    }
    let backend = game_backend(s, svc).await?;
    let bytes = q
        .get("bytes")
        .and_then(|b| b.parse::<u64>().ok())
        .unwrap_or(32 * 1024)
        .clamp(64, 256 * 1024);
    let rel = match q.get("latest_dir").filter(|d| !d.is_empty()) {
        Some(dir) => {
            let target = game_target(&backend, &docker_files::validate_rel(dir)?)?;
            let out = game_shell(&backend, docker_files::templates::NEWEST_LOG, &[&target]).await?;
            let found = out.stdout.trim();
            if found.is_empty() {
                return Err(ApiError::missing("No log files in that directory yet"));
            }
            // Echo the panel-relative path, not the container-side one.
            found
                .strip_prefix(&format!("{}/", backend.root().trim_end_matches('/')))
                .unwrap_or(found)
                .to_owned()
        }
        None => {
            let Some(rel) = q.get("path").map(String::as_str).filter(|p| !p.is_empty()) else {
                return Err(ApiError::bad("'path' (or 'latest_dir') is required"));
            };
            docker_files::validate_rel(rel)?
        }
    };
    let target = game_target(&backend, &rel)?;
    // Stat first: a missing file is a clean 404, not docker CLI noise.
    let out = game_shell(&backend, docker_files::templates::STAT, &[&target]).await?;
    if out.code != 0 {
        return Err(docker_files::exit_to_api(out.code, &out.stderr));
    }
    let size: u64 = out
        .stdout
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("stat returned a non-numeric size"))?;
    let out = backend
        .run(backend.plain_argv(
            "/usr/bin/tail",
            &["-c", &bytes.to_string(), "--", &target],
        ))
        .await?;
    if out.code != 0 {
        return Err(docker_files::exit_to_api(out.code, &out.stderr));
    }
    Ok(json!({
        "root": "game",
        "path": rel,
        "size": size,
        "bytes": bytes,
        "truncated": size > bytes,
        "content": out.stdout,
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
