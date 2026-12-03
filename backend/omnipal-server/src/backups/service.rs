//! The `Backups` service: settings access, archive listing with metadata,
//! job orchestration (REST save → tar.gz → verify), trash handling, and
//! restore. Hooks live in `hooks.rs`, the scheduler and retention in
//! `schedule.rs`.

use crate::palworld::rest::RestClient;
use crate::server::{ServerManager, Status};
use anyhow::bail;
use omnipal_core::{
    config::Config,
    error::{ApiError, Result},
    files::{atomic_write, component, safe_path},
    paths::InstancePaths,
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio::sync::{Mutex, broadcast, watch};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::archive;
use super::settings::{defaults, merge, validate_settings};
use super::types::{BackupRequest, Hooks};

/// Pre-restore copies of `Pal/Saved` kept per instance.
const PRE_RESTORE_KEEP: usize = 2;

#[derive(Clone)]
pub struct Backups {
    pub(super) config: Arc<Config>,
    pub(super) paths: InstancePaths,
    /// Where backup settings persist.
    settings_path: PathBuf,
    pub(super) server: ServerManager,
    pub(super) rest: RestClient,
    pub(super) settings: watch::Sender<Value>,
    settings_lock: Arc<Mutex<()>>,
    pub(super) job: Arc<Mutex<()>>,
    active: Arc<AtomicBool>,
    pub events: broadcast::Sender<Value>,
    pub(super) shutdown: CancellationToken,
    /// Scheduler bookkeeping (last / next scheduled run).
    pub(super) schedule: Arc<std::sync::Mutex<super::schedule::ScheduleState>>,
}
struct ActiveGuard(Arc<AtomicBool>);
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Metadata sidecar next to each archive (`<name>.tar.gz.meta.json`).
pub(super) fn meta_path(archive: &Path) -> PathBuf {
    let mut name = archive.file_name().unwrap_or_default().to_os_string();
    name.push(".meta.json");
    archive.with_file_name(name)
}

fn is_archive(name: &str) -> bool {
    name.ends_with(".tar.gz")
}

impl Backups {
    pub async fn with_settings_path(
        config: Arc<Config>,
        server: ServerManager,
        rest: RestClient,
        shutdown: CancellationToken,
        paths: InstancePaths,
        settings_path: PathBuf,
    ) -> anyhow::Result<Self> {
        tokio::fs::create_dir_all(paths.backups.join(".trash")).await?;
        let mut settings = defaults();
        match tokio::fs::read_to_string(&settings_path).await {
            Ok(s) => {
                let raw: Value = serde_yaml::from_str(&s)?;
                for key in ["manual", "auto", "pre_post"] {
                    merge(&mut settings[key], &raw[key]);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        validate_settings(&settings)?;
        let result = Self {
            config,
            paths,
            settings_path,
            server,
            rest,
            settings: watch::channel(settings).0,
            settings_lock: Arc::new(Mutex::new(())),
            job: Arc::new(Mutex::new(())),
            active: Arc::new(AtomicBool::new(false)),
            events: broadcast::channel(2048).0,
            shutdown,
            schedule: Arc::default(),
        };
        atomic_write(
            &result.settings_path,
            serde_yaml::to_string(&result.settings())?.as_bytes(),
        )
        .await?;
        Ok(result)
    }
    pub fn settings(&self) -> Value {
        self.settings.borrow().clone()
    }
    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn emit(&self, v: Value) {
        let _ = self.events.send(v);
    }
    pub async fn wait_idle(&self) {
        let _guard = self.job.lock().await;
    }
    pub async fn update_settings(&self, patch: Value) -> Result<Value> {
        let _lock = self.settings_lock.lock().await;
        let mut new = self.settings();
        for key in ["manual", "auto", "pre_post"] {
            if !patch[key].is_null() {
                if !patch[key].is_object() {
                    return Err(ApiError::bad("Settings section must be an object"));
                }
                merge(&mut new[key], &patch[key]);
            }
        }
        validate_settings(&new)?;
        atomic_write(
            &self.settings_path,
            serde_yaml::to_string(&new)
                .map_err(anyhow::Error::from)?
                .as_bytes(),
        )
        .await?;
        self.settings.send_replace(new.clone());
        Ok(new)
    }

    /// Every archive (optionally only the trash), newest first.
    pub async fn list(&self, trash: bool) -> Result<Vec<Value>> {
        let dir = if trash {
            self.paths.backups.join(".trash")
        } else {
            self.paths.backups.clone()
        };
        let mut result = Vec::new();
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(result),
            Err(e) => return Err(e.into()),
        };
        while let Some(entry) = entries.next_entry().await? {
            if !entry.file_type().await?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_archive(&name) {
                continue;
            }
            let m = entry.metadata().await?;
            let modified: chrono::DateTime<chrono::Utc> = m.modified()?.into();
            let meta = tokio::fs::read(meta_path(&entry.path()))
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .unwrap_or(Value::Null);
            let kind = if name.starts_with("auto_backup") {
                "auto"
            } else {
                "manual"
            };
            result.push(json!({"filename":name,"size_bytes":m.len(),"modified":modified.to_rfc3339(),"kind":kind,"meta":meta}));
        }
        result.sort_by(|a, b| b["modified"].as_str().cmp(&a["modified"].as_str()));
        Ok(result)
    }

    /// Resolve an archive name under the backups root (or its trash).
    pub async fn path(&self, filename: &str, trash: bool) -> Result<PathBuf> {
        component(filename)?;
        if !is_archive(filename) {
            return Err(ApiError::bad("Backup must be a .tar.gz archive"));
        }
        let relative = if trash {
            PathBuf::from(".trash").join(filename)
        } else {
            PathBuf::from(filename)
        };
        safe_path(&self.paths.backups, &relative).await
    }

    /// Move an archive (and its metadata) into or out of the trash.
    pub async fn move_trash(&self, filename: &str, restore: bool) -> Result<()> {
        let _guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        self.move_trash_unlocked(filename, restore).await
    }
    pub(super) async fn move_trash_unlocked(&self, filename: &str, restore: bool) -> Result<()> {
        let from = self.path(filename, restore).await?;
        let to = self.path(filename, !restore).await?;
        if tokio::fs::try_exists(&to).await? {
            return Err(ApiError::conflict("Destination already exists"));
        }
        tokio::fs::create_dir_all(to.parent().ok_or_else(|| ApiError::bad("Invalid path"))?)
            .await?;
        tokio::fs::rename(&from, &to).await?;
        let _ = tokio::fs::rename(meta_path(&from), meta_path(&to)).await;
        Ok(())
    }

    /// Permanently delete an archive (and its metadata).
    pub async fn delete(&self, filename: &str, trash: bool) -> Result<()> {
        let path = self.path(filename, trash).await?;
        if !tokio::fs::try_exists(&path).await? {
            return Err(ApiError::missing("Backup not found"));
        }
        tokio::fs::remove_file(&path).await?;
        let _ = tokio::fs::remove_file(meta_path(&path)).await;
        Ok(())
    }

    /// Export folder resolution: empty = backups root; relative folders live
    /// under it; absolute paths must already be inside it.
    async fn export_directory(&self, folder: &str) -> Result<PathBuf> {
        let root = &self.paths.backups;
        let folder_path = Path::new(folder);
        if folder.is_empty() {
            return Ok(root.clone());
        }
        let relative = if folder_path.is_absolute() {
            let canonical = tokio::fs::canonicalize(root).await?;
            folder_path
                .strip_prefix(&canonical)
                .map_err(|_| ApiError::bad("Export folder must be inside the backups directory"))?
                .to_path_buf()
        } else {
            folder_path.to_path_buf()
        };
        safe_path(root, &relative).await
    }

    pub async fn run(&self, request: BackupRequest) -> Result<Value> {
        component(&request.tag)?;
        component(&request.prefix)?;
        if !["deflate", "store"].contains(&request.compression.as_str()) {
            return Err(ApiError::bad("Compression must be deflate or store"));
        }
        let hooks: Hooks = serde_json::from_value(self.settings()["pre_post"].clone())
            .map_err(|e| ApiError::bad(e.to_string()))?;
        if request.run_hooks {
            hooks.validate()?;
        }
        // Job owns its lock and continues even if its HTTP client disconnects.
        let guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        self.active.store(true, Ordering::Release);
        let service = self.clone();
        Ok(tokio::spawn(async move {
            let _guard = guard;
            let _active = ActiveGuard(service.active.clone());
            service.run_inner(request, hooks).await
        })
        .await
        .map_err(anyhow::Error::from)?)
    }

    async fn run_inner(&self, r: BackupRequest, hooks: Hooks) -> Value {
        let started = Instant::now();
        self.emit(json!({"type":"status","phase":"pre","message":"Starting backup"}));
        self.emit(json!({"type":"progress","percent":2,"message":"pre-hooks"}));
        let live = !r.dry_run && self.server.snapshot().status == Status::Running;
        let result = async {
            if r.run_hooks {
                self.phase("pre", &hooks.before, r.dry_run).await?;
            }
            if self.shutdown.is_cancelled() {
                bail!("Backup cancelled during shutdown");
            }
            if r.dry_run {
                self.emit(json!({"type":"status","phase":"archive","message":"Dry-run: no archive written"}));
                return Ok::<_, anyhow::Error>(None);
            }
            // The game's endpoints never save on their own; ask it to flush
            // the world to disk first so the archive is not half a tick old.
            if live && r.save_first {
                self.emit(json!({"type":"output","stream":"pre","line":"[panel] REST save"}));
                match self.rest.save().await {
                    Ok(()) => {
                        // Give the save a moment to land before reading files.
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    }
                    Err(e) => {
                        self.emit(json!({"type":"output","stream":"pre","line":format!("[panel] REST save failed ({e}); copying files as-is")}));
                    }
                }
            }
            self.emit(json!({"type":"status","phase":"archive","message":"Creating archive"}));
            let directory = self.export_directory(&r.export_folder).await?;
            tokio::fs::create_dir_all(&directory).await?;
            let filename = format!(
                "{}{}_{}_{}.tar.gz",
                r.prefix,
                if r.tag.is_empty() { String::new() } else { format!("_{}", r.tag) },
                chrono::Utc::now().format("%Y-%m-%d-%H%M%S"),
                &Uuid::new_v4().simple().to_string()[..8]
            );
            let destination = directory.join(&filename);
            let source = self.paths.server.clone();
            let events = self.events.clone();
            let dest = destination.clone();
            let compression = r.compression.clone();
            let stats = tokio::task::spawn_blocking(move || {
                let progress = |done: u64, total: u64| {
                    let pct = if total == 0 { 80 } else { 5 + (done * 75 / total.max(1)).min(75) };
                    let _ = events.send(json!({"type":"progress","percent":pct,"message":"archiving","done_bytes":done,"total_bytes":total}));
                };
                archive::create(&source, &dest, &compression, &progress)
            })
            .await??;
            self.emit(json!({"type":"output","stream":"archive","line":format!(
                "Created {filename}: {} files, {} MB, {} game backup/log files skipped",
                stats.files,
                stats.bytes / (1024 * 1024),
                stats.skipped,
            )}));
            Ok(Some((destination, filename, stats)))
        }
        .await;
        self.emit(json!({"type":"progress","percent":85,"message":"post-hooks"}));
        let post = if r.run_hooks {
            self.phase("post", &hooks.after, r.dry_run).await
        } else {
            Ok(())
        };
        let result = match (result, post) {
            (Ok(file), Ok(())) => Ok(file),
            (Err(e), _) | (_, Err(e)) => Err(e),
        };
        let value = match result {
            Ok(Some((destination, filename, stats))) => {
                // Verify after the hooks so the server is never delayed for it.
                let verified = if r.verify {
                    self.emit(json!({"type":"progress","percent":92,"message":"verifying"}));
                    let path = destination.clone();
                    match tokio::task::spawn_blocking(move || archive::verify(&path)).await {
                        Ok(Ok(_)) => Some(true),
                        Ok(Err(e)) => {
                            self.emit(json!({"type":"error","message":format!("Verification failed: {e}")}));
                            Some(false)
                        }
                        Err(_) => None,
                    }
                } else {
                    None
                };
                let size = tokio::fs::metadata(&destination)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                let meta = json!({
                    "tag": r.tag, "created_at": chrono::Utc::now().to_rfc3339(),
                    "duration_ms": started.elapsed().as_millis() as u64, "live": live, "files": stats.files,
                    "bytes": stats.bytes, "size_bytes": size, "skipped": stats.skipped,
                    "compression": r.compression, "verified": verified,
                    "build_id": self.server.snapshot().build_id,
                });
                let _ = atomic_write(&meta_path(&destination), meta.to_string().as_bytes()).await;
                self.emit(json!({"type":"progress","percent":100,"message":"done"}));
                if verified == Some(false) {
                    json!({"success":false,"filename":filename,"message":"Backup written but failed verification","meta":meta})
                } else {
                    json!({"success":true,"filename":filename,"message":"Backup complete","meta":meta})
                }
            }
            Ok(None) => {
                self.emit(json!({"type":"progress","percent":100,"message":"done"}));
                json!({"success":true,"filename":null,"message":"Dry run complete"})
            }
            Err(e) => {
                tracing::error!(error=?e,"backup failed");
                self.emit(json!({"type":"error","message":e.to_string()}));
                json!({"success":false,"filename":null,"message":e.to_string()})
            }
        };
        let mut event = value.clone();
        event["type"] = json!("done");
        self.emit(event);
        value
    }

    /// Re-read an archive end to end and record the result.
    pub async fn verify(&self, filename: &str) -> Result<Value> {
        let path = self.path(filename, false).await?;
        let (p,) = (path.clone(),);
        let started = Instant::now();
        let outcome = tokio::task::spawn_blocking(move || archive::verify(&p))
            .await
            .map_err(anyhow::Error::from)?;
        let meta_file = meta_path(&path);
        let mut meta = tokio::fs::read(&meta_file)
            .await
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or_else(|| json!({}));
        let ok = outcome.is_ok();
        meta["verified"] = json!(ok);
        meta["verified_at"] = json!(chrono::Utc::now().to_rfc3339());
        let _ = atomic_write(&meta_file, meta.to_string().as_bytes()).await;
        Ok(match outcome {
            Ok((entries, bytes)) => {
                json!({"ok":true,"entries":entries,"bytes":bytes,"elapsed_ms":started.elapsed().as_millis() as u64})
            }
            Err(e) => json!({"ok":false,"error":e.to_string()}),
        })
    }

    /// Restore an archive over `Pal/Saved`. The current tree is kept under
    /// `backups/.pre-restore/<ts>/` (newest two), so a bad restore can be undone.
    pub async fn restore(&self, filename: &str, start_after: bool) -> Result<()> {
        let guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        let path = self.path(filename, false).await?;
        // Reject impossible archives before stopping the server: a restore
        // that cannot succeed must not be the reason the server goes down.
        archive::prevalidate(&path)
            .map_err(|e| ApiError::bad(format!("{e}; the server was left running")))?;
        self.server.action("stop").await?;
        let paths = self.paths.clone();
        let staging = paths
            .backups
            .join(format!(".restore-{}", Uuid::new_v4().simple()));
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let files = archive::extract_to(&path, &staging)?;
            anyhow::ensure!(files > 0, "archive is empty");
            let restored = staging.join(archive::ROOT);
            anyhow::ensure!(
                restored.is_dir(),
                "archive has no {}/ directory",
                archive::ROOT
            );
            // Keep a copy of the current tree.
            let keep = paths.backups.join(".pre-restore");
            std::fs::create_dir_all(&keep)?;
            let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
            std::fs::create_dir_all(keep.join(stamp.to_string()))?;
            std::fs::rename(
                &paths.server,
                keep.join(stamp.to_string()).join(archive::ROOT),
            )
            .or_else(|_| {
                copy_dir(
                    &paths.server,
                    &keep.join(stamp.to_string()).join(archive::ROOT),
                )
            })?;
            std::fs::create_dir_all(&paths.server)?;
            copy_dir(&restored, &paths.server)?;
            let _ = std::fs::remove_dir_all(&staging);
            prune_pre_restore(&keep);
            Ok::<_, anyhow::Error>(())
        })
        .await
        .map_err(anyhow::Error::from)??;
        if start_after {
            self.server.action("start").await?;
        }
        Ok(())
    }
}

fn copy_dir(from: &Path, to: &Path) -> anyhow::Result<()> {
    for entry in walkdir::WalkDir::new(from).follow_links(false) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(from)?;
        let target = to.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            std::fs::create_dir_all(target.parent().unwrap())?;
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Keep only the newest [`PRE_RESTORE_KEEP`] pre-restore copies.
fn prune_pre_restore(root: &Path) {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, path) in found.into_iter().skip(PRE_RESTORE_KEEP) {
        let _ = std::fs::remove_dir_all(path);
    }
}
