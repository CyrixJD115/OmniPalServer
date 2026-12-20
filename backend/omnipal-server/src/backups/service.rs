//! The `Backups` service: settings access, archive listing with metadata,
//! job orchestration (REST save → tar.gz → verify), the game's own
//! snapshots (list / export / restore), trash handling, and archive restore.
//! Hooks live in `hooks.rs`, the scheduler and retention in `schedule.rs`,
//! and the filesystem swaps in `restore.rs`.

use crate::backups::native::{self, NativeBackup, NativeKind};
use crate::palworld::{
    rest::RestClient,
    saves::{UploadedWorld, active_world},
    worlds::{self, Target},
};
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
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, broadcast, watch};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::archive::{self, Section};
use super::restore as swap;
use super::settings::{defaults, merge, validate_settings};
use super::types::{BackupRequest, Hooks, NativeExportRequest, RestoreOptions};

/// Pre-restore copies of the save tree kept per instance.
const PRE_RESTORE_KEEP: usize = 2;
/// Safety archives kept per instance; older ones go to the trash.
const SAFETY_KEEP: usize = 5;
/// How long a stop may take before a restore gives up (the graceful ladder
/// itself allows a minute, then docker stop, then kill).
const STOP_TIMEOUT: Duration = Duration::from_secs(180);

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

/// `manual` (by hand), `auto` (the schedule), or `safety` (taken by the
/// panel right before a restore replaced the save tree).
fn kind_of(name: &str) -> &'static str {
    if name.starts_with("auto_backup") {
        "auto"
    } else if name.starts_with("pre_restore") {
        "safety"
    } else {
        "manual"
    }
}

fn archive_filename(prefix: &str, tag: &str) -> String {
    format!(
        "{}{}_{}_{}.tar.gz",
        prefix,
        if tag.is_empty() {
            String::new()
        } else {
            format!("_{tag}")
        },
        chrono::Utc::now().format("%Y-%m-%d-%H%M%S"),
        &Uuid::new_v4().simple().to_string()[..8]
    )
}

/// Unique folder name for one restore's displaced trees.
fn keep_stamp() -> String {
    format!(
        "{}-{}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S"),
        &Uuid::new_v4().simple().to_string()[..4]
    )
}

/// Which optional sections an archive carries.
#[derive(Clone, Copy)]
struct Include {
    configs: bool,
    whitelist_bans: bool,
    mods: bool,
}

impl Include {
    fn flags(configs: bool, whitelist_bans: bool, mods: bool) -> Self {
        Self {
            configs,
            whitelist_bans,
            mods,
        }
    }
    fn list(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.configs {
            out.push("configs");
        }
        if self.whitelist_bans {
            out.push("whitelist_bans");
        }
        if self.mods {
            out.push("mods");
        }
        out
    }
}

/// Everything `finish_archive` needs to close out one written archive.
struct Finish {
    destination: PathBuf,
    filename: String,
    stats: archive::Stats,
    started: Instant,
    compression: String,
    verify: bool,
    live: bool,
    tag: String,
    /// `live`, `scheduled`, `native`, or `pre-restore`.
    source: &'static str,
    includes: Vec<&'static str>,
    /// Extra sidecar fields (world, native id, …).
    extra: Value,
    message: &'static str,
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
    /// One line in the instance console, so restores leave a trace where
    /// the server operator already looks.
    async fn note(&self, line: String) {
        self.server.console.publish_note(line).await;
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
            result.push(json!({"filename":name,"size_bytes":m.len(),"modified":modified.to_rfc3339(),"kind":kind_of(&name),"meta":meta}));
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

    // ---- Archive plans -----------------------------------------------------

    /// `Panel/` and `Mods/` sections for whichever extras are ticked.
    fn extra_sections(&self, include: Include) -> Vec<Section> {
        let mut plan = Vec::new();
        if include.whitelist_bans {
            plan.push(Section::file(
                self.paths.whitelist_path.clone(),
                format!("{}/whitelist.yaml", archive::PANEL),
            ));
            plan.push(Section::file(
                self.paths.root.join("bans.yaml"),
                format!("{}/bans.yaml", archive::PANEL),
            ));
        }
        if include.mods {
            plan.push(Section::tree(
                self.paths.mods.clone(),
                format!("{}/mods", archive::MODS),
                &[],
            ));
            plan.push(Section::tree(
                self.paths.logicmods.clone(),
                format!("{}/logicmods", archive::MODS),
                &[],
            ));
            plan.push(Section::tree(
                self.paths.pakmods.clone(),
                format!("{}/pakmods", archive::MODS),
                &[],
            ));
            // Native mods live loose in Win64 among the game's binaries:
            // archive each one by name.
            for name in crate::palworld::native_mods::list(
                &self.paths.win64,
                &self.paths.native_manifest_path,
            ) {
                let source = self.paths.win64.join(&name);
                let prefix = format!("{}/native/{name}", archive::MODS);
                plan.push(if source.is_dir() {
                    Section::tree(source, prefix, &[])
                } else {
                    Section::file(source, prefix)
                });
            }
        }
        plan
    }

    /// A live export of `Pal/Saved` (the game's own `backup/` folders,
    /// crash dumps, and logs are never archived).
    fn live_plan(&self, include: Include) -> Vec<Section> {
        let mut skip: Vec<&'static str> = archive::SKIP_DIRS.to_vec();
        if !include.configs {
            skip.push("Config");
        }
        let mut plan = vec![Section::tree(&self.paths.server, archive::ROOT, &skip)];
        plan.extend(self.extra_sections(include));
        plan
    }

    /// One of the game's snapshots as a portable archive: the snapshot
    /// where the world lives, plus whichever extras are ticked.
    fn native_plan(&self, backup: &NativeBackup, include: Include) -> Vec<Section> {
        let world = format!(
            "{}/SaveGames/{}/{}",
            archive::ROOT,
            backup.account,
            backup.world
        );
        let mut plan = match backup.kind {
            NativeKind::World => vec![Section::tree(&backup.path, &world, archive::SKIP_DIRS)],
            NativeKind::LevelOnly => {
                vec![Section::file(&backup.path, format!("{world}/Level.sav"))]
            }
        };
        if include.configs {
            plan.push(Section::tree(
                self.paths.config_dir(),
                format!("{}/Config/WindowsServer", archive::ROOT),
                &[],
            ));
        }
        plan.extend(self.extra_sections(include));
        plan
    }

    /// Create `dest` from `plan` on the blocking pool, reporting progress.
    async fn write_plan(
        &self,
        plan: Vec<Section>,
        dest: PathBuf,
        compression: &str,
    ) -> anyhow::Result<archive::Stats> {
        let events = self.events.clone();
        let compression = compression.to_owned();
        tokio::task::spawn_blocking(move || {
            let progress = |done: u64, total: u64| {
                let pct = if total == 0 {
                    80
                } else {
                    5 + (done * 75 / total.max(1)).min(75)
                };
                let _ = events.send(json!({"type":"progress","percent":pct,"message":"archiving","done_bytes":done,"total_bytes":total}));
            };
            archive::create(&plan, &dest, &compression, &progress)
        })
        .await
        .map_err(anyhow::Error::from)?
    }

    /// Verify (optionally), write the sidecar, and report a finished
    /// archive. Emits the closing `done` event.
    async fn finish_archive(&self, f: Finish) -> Value {
        // Verify after the hooks so the server is never delayed for it.
        let verified = if f.verify {
            self.emit(json!({"type":"progress","percent":92,"message":"verifying"}));
            let path = f.destination.clone();
            match tokio::task::spawn_blocking(move || archive::verify(&path)).await {
                Ok(Ok(_)) => Some(true),
                Ok(Err(e)) => {
                    self.emit(
                        json!({"type":"error","message":format!("Verification failed: {e}")}),
                    );
                    Some(false)
                }
                Err(_) => None,
            }
        } else {
            None
        };
        let size = tokio::fs::metadata(&f.destination)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let mut meta = json!({
            "tag": f.tag, "created_at": chrono::Utc::now().to_rfc3339(),
            "duration_ms": f.started.elapsed().as_millis() as u64, "live": f.live,
            "files": f.stats.files, "bytes": f.stats.bytes, "size_bytes": size,
            "skipped": f.stats.skipped, "compression": f.compression, "verified": verified,
            "build_id": self.server.snapshot().build_id, "source": f.source,
            "includes": f.includes,
        });
        if let Some(extra) = f.extra.as_object() {
            for (key, value) in extra {
                meta[key] = value.clone();
            }
        }
        let _ = atomic_write(&meta_path(&f.destination), meta.to_string().as_bytes()).await;
        self.emit(json!({"type":"progress","percent":100,"message":"done"}));
        let value = if verified == Some(false) {
            json!({"success":false,"filename":f.filename,"message":"Backup written but failed verification","meta":meta})
        } else {
            json!({"success":true,"filename":f.filename,"message":f.message,"meta":meta})
        };
        let mut event = value.clone();
        event["type"] = json!("done");
        self.emit(event);
        value
    }

    fn fail(&self, e: &anyhow::Error) -> Value {
        tracing::error!(error=?e, "backup job failed");
        self.emit(json!({"type":"error","message":e.to_string()}));
        let value = json!({"success":false,"filename":null,"message":e.to_string()});
        let mut event = value.clone();
        event["type"] = json!("done");
        self.emit(event);
        value
    }

    // ---- Live export ("Back up now") ---------------------------------------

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
        let include = Include::flags(r.include_configs, r.include_whitelist_bans, r.include_mods);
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
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                    }
                    Err(e) => {
                        self.emit(json!({"type":"output","stream":"pre","line":format!("[panel] REST save failed ({e}); copying files as-is")}));
                    }
                }
            }
            self.emit(json!({"type":"status","phase":"archive","message":"Creating archive"}));
            let directory = self.export_directory(&r.export_folder).await?;
            tokio::fs::create_dir_all(&directory).await?;
            let filename = archive_filename(&r.prefix, &r.tag);
            let plan = self.live_plan(include);
            let stats = self
                .write_plan(plan, directory.join(&filename), &r.compression)
                .await?;
            self.emit(json!({"type":"output","stream":"archive","line":format!(
                "Created {filename}: {} files, {} MB, {} game backup/log files skipped",
                stats.files,
                stats.bytes / (1024 * 1024),
                stats.skipped,
            )}));
            Ok(Some((directory.join(&filename), filename, stats)))
        }
        .await;
        self.emit(json!({"type":"progress","percent":85,"message":"post-hooks"}));
        let post = if r.run_hooks {
            self.phase("post", &hooks.after, r.dry_run).await
        } else {
            Ok(())
        };
        match (result, post) {
            (Ok(Some((destination, filename, stats))), Ok(())) => {
                let source = if r.tag == "auto" { "scheduled" } else { "live" };
                self.finish_archive(Finish {
                    destination,
                    filename,
                    stats,
                    started,
                    compression: r.compression,
                    verify: r.verify,
                    live,
                    tag: r.tag,
                    source,
                    includes: include.list(),
                    extra: json!({}),
                    message: "Backup complete",
                })
                .await
            }
            (Ok(None), Ok(())) => {
                self.emit(json!({"type":"progress","percent":100,"message":"done"}));
                let value = json!({"success":true,"filename":null,"message":"Dry run complete"});
                let mut event = value.clone();
                event["type"] = json!("done");
                self.emit(event);
                value
            }
            (Err(e), _) | (_, Err(e)) => self.fail(&e),
        }
    }

    /// Re-read an archive end to end and record the result.
    pub async fn verify(&self, filename: &str) -> Result<Value> {
        let path = self.path(filename, false).await?;
        let p = path.clone();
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

    // ---- The game's own backups --------------------------------------------

    /// Whether the game's rolling backups are switched on
    /// (`bIsUseBackupSaveData` in PalWorldSettings.ini).
    fn native_enabled(paths: &InstancePaths) -> bool {
        let Ok(text) = std::fs::read_to_string(paths.palworld_settings_path()) else {
            // No file yet: the panel's own default applies.
            return true;
        };
        let settings = crate::palworld::settings::WorldSettings::parse(&text);
        settings
            .entries
            .iter()
            .find(|entry| entry.key == "bIsUseBackupSaveData")
            .map(|entry| {
                crate::palworld::settings::parse_typed(&entry.key, &entry.raw) == Value::Bool(true)
            })
            // Present but unparseable: leave the switch alone.
            .unwrap_or(true)
    }

    /// Every snapshot the game keeps, per world, newest first.
    pub async fn native_list(&self) -> Result<Value> {
        let paths = self.paths.clone();
        let value = tokio::task::spawn_blocking(move || {
            let active = crate::palworld::saves::active_world(&paths.server);
            let list = native::scan(&paths.save_games_dir(), active.as_deref());
            json!({
                "enabled": Self::native_enabled(&paths),
                "active_world": active,
                "total": list.len(),
                "worlds": native::worlds(&list),
                "backups": list.iter().map(NativeBackup::to_json).collect::<Vec<_>>(),
            })
        })
        .await
        .map_err(anyhow::Error::from)?;
        Ok(value)
    }

    async fn find_native(&self, id: &str) -> Result<Option<NativeBackup>> {
        let paths = self.paths.clone();
        let id = id.to_owned();
        let found = tokio::task::spawn_blocking(move || {
            native::resolve(
                &paths.save_games_dir(),
                crate::palworld::saves::active_world(&paths.server).as_deref(),
                &id,
            )
        })
        .await
        .map_err(anyhow::Error::from)?;
        Ok(found)
    }

    /// Turn one of the game's snapshots into a portable archive.
    pub async fn export_native(&self, request: NativeExportRequest) -> Result<Value> {
        component(&request.tag)?;
        component(&request.prefix)?;
        if !["deflate", "store"].contains(&request.compression.as_str()) {
            return Err(ApiError::bad("Compression must be deflate or store"));
        }
        // Refuse before taking the job lock so nothing is left waiting.
        let backup = self.find_native(&request.id).await?.ok_or_else(|| {
            ApiError::missing("That backup is gone; the game prunes its own snapshots")
        })?;
        if backup.kind == NativeKind::LevelOnly {
            return Err(ApiError::bad(
                "This snapshot holds only the world level (an older format): it can be restored, but not exported",
            ));
        }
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
            service.export_native_inner(request, backup).await
        })
        .await
        .map_err(anyhow::Error::from)?)
    }

    async fn export_native_inner(&self, r: NativeExportRequest, backup: NativeBackup) -> Value {
        let started = Instant::now();
        let include = Include::flags(r.include_configs, r.include_whitelist_bans, r.include_mods);
        self.emit(json!({"type":"status","phase":"archive","message":format!("Exporting {}", backup.name)}));
        self.emit(json!({"type":"progress","percent":2,"message":"planning"}));
        let result: anyhow::Result<(PathBuf, String, archive::Stats)> = async {
            if self.shutdown.is_cancelled() {
                bail!("Export cancelled during shutdown");
            }
            let directory = self
                .export_directory(&r.export_folder)
                .await
                .map_err(anyhow::Error::from)?;
            tokio::fs::create_dir_all(&directory).await?;
            let filename = archive_filename(&r.prefix, &r.tag);
            let plan = self.native_plan(&backup, include);
            let stats = self
                .write_plan(plan, directory.join(&filename), &r.compression)
                .await?;
            self.emit(json!({"type":"output","stream":"archive","line":format!(
                "Exported {} as {filename}: {} files, {} MB",
                backup.name,
                stats.files,
                stats.bytes / (1024 * 1024),
            )}));
            Ok((directory.join(&filename), filename, stats))
        }
        .await;
        match result {
            Ok((destination, filename, stats)) => {
                self.finish_archive(Finish {
                    destination,
                    filename,
                    stats,
                    started,
                    compression: r.compression,
                    verify: r.verify,
                    live: false,
                    tag: r.tag,
                    source: "native",
                    includes: include.list(),
                    extra: json!({
                        "world": format!("{}/{}", backup.account, backup.world),
                        "native": backup.id,
                        "native_name": backup.name,
                        "native_created": backup.created.to_rfc3339(),
                    }),
                    message: "Backup exported",
                })
                .await
            }
            Err(e) => self.fail(&e),
        }
    }

    // ---- Restore ------------------------------------------------------------

    /// Stop the server and wait until it is really down. `action("stop")`
    /// answers as soon as the graceful ladder starts; swapping files under
    /// a server that is still shutting down corrupts the save.
    async fn stop_and_wait(&self) -> anyhow::Result<()> {
        // A cloned receiver has not seen the current value yet; the loop
        // marks it seen before waiting. Each borrow ends before an await: a
        // watch guard is not Send and must not be held across one.
        let mut state = self.server.state.clone();
        let already = state.borrow().status == Status::Stopped;
        if !already && let Err(e) = self.server.action("stop").await {
            let stopped_now = state.borrow().status == Status::Stopped;
            if !stopped_now {
                return Err(e.context("the server did not stop"));
            }
        }
        let deadline = tokio::time::Instant::now() + STOP_TIMEOUT;
        loop {
            if state.borrow_and_update().status == Status::Stopped {
                return Ok(());
            }
            tokio::select! {
                changed = state.changed() => {
                    if changed.is_err() {
                        // The supervisor is gone; only a stopped server is safe.
                        if state.borrow().status == Status::Stopped {
                            return Ok(());
                        }
                        bail!("the server supervisor stopped before the server did");
                    }
                }
                _ = tokio::time::sleep_until(deadline) => {
                    bail!("the server did not stop within {} seconds", STOP_TIMEOUT.as_secs());
                }
            }
        }
    }

    /// Archive the save (all of `Pal/Saved`, or one world) before anything
    /// replaces it, so a bad restore or switch is always undoable from the
    /// Backups page. Returns the archive name, or `None` when there is
    /// nothing to archive.
    async fn safety_export(&self, scope: &Safety) -> anyhow::Result<Option<String>> {
        if !self.paths.server.join("SaveGames").is_dir() {
            return Ok(None);
        }
        self.emit(json!({"type":"status","phase":"safety","message":"Archiving the current save before replacing it"}));
        let filename = archive_filename("pre_restore", scope.tag);
        let destination = self.paths.backups.join(&filename);
        let world = scope
            .world
            .as_ref()
            .filter(|id| self.paths.save_games_dir().join("0").join(id).is_dir());
        let plan = match world {
            Some(id) => vec![
                Section::tree(
                    self.paths.save_games_dir().join("0").join(id),
                    Path::new(archive::ROOT).join("SaveGames/0").join(id),
                    archive::SKIP_DIRS,
                ),
                Section::tree(
                    self.paths.server.join("Config"),
                    Path::new(archive::ROOT).join("Config"),
                    archive::SKIP_DIRS,
                ),
            ],
            None => vec![Section::tree(
                &self.paths.server,
                archive::ROOT,
                archive::SKIP_DIRS,
            )],
        };
        let stats = self
            .write_plan(plan, destination.clone(), "deflate")
            .await?;
        let meta = json!({
            "tag": scope.tag, "created_at": chrono::Utc::now().to_rfc3339(), "live": false,
            "files": stats.files, "bytes": stats.bytes,
            "size_bytes": std::fs::metadata(&destination).map(|m| m.len()).unwrap_or(0),
            "skipped": stats.skipped, "compression": "deflate", "verified": null,
            "build_id": self.server.snapshot().build_id, "source": "pre-restore",
            "includes": ["configs"],
        });
        let _ = atomic_write(&meta_path(&destination), meta.to_string().as_bytes()).await;
        self.emit(json!({"type":"output","stream":"safety","line":format!(
            "Safety archive {filename}: {} files, {} MB",
            stats.files,
            stats.bytes / (1024 * 1024),
        )}));
        self.prune_safety().await;
        Ok(Some(filename))
    }

    /// Keep the newest [`SAFETY_KEEP`] safety archives; older ones go to
    /// the trash (where the usual trash age applies).
    async fn prune_safety(&self) {
        let Ok(list) = self.list(false).await else {
            return;
        };
        let mut seen = 0usize;
        for archive in list {
            if archive["kind"] != "safety" {
                continue;
            }
            seen += 1;
            if seen > SAFETY_KEEP
                && let Some(name) = archive["filename"].as_str()
                && let Err(e) = self.move_trash_unlocked(name, false).await
            {
                tracing::debug!(%e, "could not trash an old safety archive");
            }
        }
    }

    fn keep_dir(&self) -> PathBuf {
        self.paths.backups.join(".pre-restore").join(keep_stamp())
    }

    /// Shared restore skeleton. The caller already holds the job lock and
    /// has checked its source exists; this stops the server (remembering
    /// whether it was running), archives the current save, runs `swap` on
    /// the blocking pool, and puts the server back if anything fails.
    async fn restore_with<F>(&self, start_after: bool, scope: Safety, swap: F) -> Result<()>
    where
        F: FnOnce() -> anyhow::Result<String> + Send + 'static,
    {
        let was_running = self.server.snapshot().status == Status::Running;
        self.emit(json!({"type":"status","phase":"restore","message":"Stopping the server"}));
        // The UI is now in "job running"; every exit below must close it.
        if let Err(e) = self.stop_and_wait().await {
            let message = e.to_string();
            self.emit(json!({"type":"error","message":message}));
            self.emit(json!({"type":"done","success":false,"filename":null,"message":message}));
            return Err(e.into());
        }
        let safety = match self.safety_export(&scope).await {
            Ok(name) => name,
            Err(e) => {
                return self
                    .restore_failed(was_running, e, "nothing was replaced")
                    .await;
            }
        };
        let outcome = tokio::task::spawn_blocking(swap)
            .await
            .unwrap_or_else(|e| Err(anyhow::Error::from(e)));
        let summary = match outcome {
            Ok(summary) => summary,
            Err(e) => {
                let tail = format!(
                    "the {} did not finish; the previous save is kept as {}",
                    scope.what,
                    safety.as_deref().unwrap_or("a pre-restore copy")
                );
                return self.restore_failed(was_running, e, &tail).await;
            }
        };
        let kept = safety
            .as_deref()
            .map(|s| format!("; the previous save is kept as {s}"))
            .unwrap_or_default();
        self.note(format!("{summary}{kept}")).await;
        self.emit(json!({"type":"done","success":true,"filename":safety,"message":summary}));
        if start_after && let Err(e) = self.server.action("start").await {
            return Err(ApiError::conflict(format!(
                "{summary}, but the server did not start: {e:#}"
            )));
        }
        Ok(())
    }

    /// A restore died after the server was stopped: put the server back if
    /// it was running, tell the UI the job is over, and report what happened.
    async fn restore_failed(&self, was_running: bool, e: anyhow::Error, tail: &str) -> Result<()> {
        let message = format!("{e:#}; {tail}");
        if was_running && let Err(start) = self.server.action("start").await {
            tracing::warn!(error = %start, "could not restart the server after a failed restore");
        }
        self.emit(json!({"type":"error","message":message}));
        self.emit(json!({"type":"done","success":false,"filename":null,"message":message}));
        Err(ApiError::conflict(message))
    }

    /// Restore an archive. The save tree is archived first, the server is
    /// stopped and waited for, and only the trees the archive carries are
    /// replaced — other worlds, the configs, and the game's own `backup/`
    /// folders survive. Displaced trees are kept under
    /// `backups/.pre-restore/<stamp>/` (newest two).
    pub async fn restore(&self, filename: &str, opts: RestoreOptions) -> Result<()> {
        let _guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        let path = self.path(filename, false).await?;
        // Reject impossible archives before stopping the server: a restore
        // that cannot succeed must not be the reason the server goes down.
        archive::prevalidate(&path)
            .map_err(|e| ApiError::bad(format!("{e}; the server was left running")))?;
        let paths = self.paths.clone();
        let staging = paths
            .backups
            .join(format!(".restore-{}", Uuid::new_v4().simple()));
        let keep = self.keep_dir();
        let keep_root = paths.backups.join(".pre-restore");
        let label = filename.to_owned();
        self.restore_with(opts.start_after, Safety::RESTORE, move || {
            let files = archive::extract_to(&path, &staging)?;
            anyhow::ensure!(files > 0, "archive is empty");
            let restored = staging.join(archive::ROOT);
            anyhow::ensure!(
                restored.is_dir(),
                "archive has no {}/ directory",
                archive::ROOT
            );
            std::fs::create_dir_all(&keep)?;
            swap::restore_saved(&paths.server, &restored, &keep)?;
            swap::restore_extras(
                &staging,
                &paths,
                &keep,
                opts.restore_panel,
                opts.restore_mods,
            )?;
            let _ = std::fs::remove_dir_all(&staging);
            prune_pre_restore(&keep_root);
            Ok(format!("Restored archive {label} ({files} files)"))
        })
        .await
    }

    /// Copy one of the game's own snapshots back over its world. The
    /// current save is archived first and the previous world kept under
    /// `backups/.pre-restore/`; every other snapshot is left in place.
    pub async fn restore_native(&self, id: &str, opts: RestoreOptions) -> Result<()> {
        let _guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        // Look the snapshot up before stopping anything, so a stale id
        // never takes the server down for nothing.
        if self.find_native(id).await?.is_none() {
            return Err(ApiError::missing(
                "That backup is gone; the game prunes its own snapshots",
            ));
        }
        let paths = self.paths.clone();
        let keep = self.keep_dir();
        let keep_root = paths.backups.join(".pre-restore");
        let id = id.to_owned();
        self.restore_with(opts.start_after, Safety::RESTORE, move || {
            // Re-resolve now that the game is down and can no longer prune it.
            let backup = native::resolve(
                &paths.save_games_dir(),
                crate::palworld::saves::active_world(&paths.server).as_deref(),
                &id,
            )
            .ok_or_else(|| {
                anyhow::anyhow!("that Palworld backup disappeared while the server was stopping")
            })?;
            std::fs::create_dir_all(&keep)?;
            swap::restore_native(&paths.save_games_dir(), &backup, &keep)?;
            prune_pre_restore(&keep_root);
            Ok(format!("Restored Palworld backup {}", backup.name))
        })
        .await
    }

    // ---- Worlds -------------------------------------------------------------

    /// Load another world (or a new one): stop the server, archive the
    /// current world, swap the settings and the active id, start again.
    /// `start_after: None` starts the server only if it was up. Returns
    /// whether it was started.
    pub async fn switch_world(&self, target: Target, start_after: Option<bool>) -> Result<bool> {
        let _guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        // Refuse what cannot work before taking the server down for it.
        let paths = self.paths.clone();
        let (target, active) = tokio::task::spawn_blocking(move || {
            worlds::check_target(&paths, &target)?;
            Ok::<_, anyhow::Error>((target, active_world(&paths.server)))
        })
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|e| ApiError::bad(e.to_string()))?;
        let start = start_after.unwrap_or_else(|| self.server.snapshot().status.is_live());
        let scope = Safety {
            tag: "world-switch",
            what: "world switch",
            world: active,
        };
        let paths = self.paths.clone();
        self.restore_with(start, scope, move || {
            let new = matches!(target, Target::New { .. });
            let name = worlds::switch(&paths, &target)?;
            Ok(if new {
                format!("Set up the new world '{name}'")
            } else {
                format!("Switched to the world '{name}'")
            })
        })
        .await?;
        Ok(start)
    }

    /// Add an uploaded world. It is never made the active one. `None` when
    /// a world with this id exists and `replace` is off.
    pub async fn import_world(
        &self,
        upload: Arc<UploadedWorld>,
        replace: bool,
    ) -> Result<Option<u64>> {
        let _guard = self
            .job
            .clone()
            .try_lock_owned()
            .map_err(|_| ApiError::conflict("A backup job is already running"))?;
        let root = self.paths.save_games_dir().join("0");
        let live = root.join(&upload.guid);
        let taken = live.exists();
        if taken {
            if !replace {
                return Ok(None);
            }
            if active_world(&self.paths.server).as_deref() == Some(upload.guid.as_str())
                && self.server.snapshot().status != Status::Stopped
            {
                return Err(ApiError::conflict(
                    "The server is using this world. Stop it before replacing the world",
                ));
            }
            self.safety_export(&Safety {
                tag: "world-import",
                what: "import",
                world: Some(upload.guid.clone()),
            })
            .await?;
        }
        let keep = self.keep_dir();
        let keep_root = self.paths.backups.join(".pre-restore");
        let files = tokio::task::spawn_blocking(move || {
            // Written aside first: a full disk must not leave half a world.
            let staging = root.join(format!(".import-{}", Uuid::new_v4().simple()));
            let result = upload.write_to(&staging).and_then(|files| {
                if taken {
                    let kept = keep.join("Saved/SaveGames/0").join(&upload.guid);
                    swap::swap_world(&live, &staging, &kept)?;
                    prune_pre_restore(&keep_root);
                } else {
                    std::fs::rename(&staging, &live)?;
                }
                Ok(files)
            });
            let _ = std::fs::remove_dir_all(&staging);
            result
        })
        .await
        .map_err(anyhow::Error::from)??;
        Ok(Some(files))
    }
}

/// What a safety archive covers, and how to speak of the job it protects.
struct Safety {
    tag: &'static str,
    what: &'static str,
    /// Only this world and the configs; `None` (or a world without a
    /// folder) archives the whole save tree.
    world: Option<String>,
}

impl Safety {
    const RESTORE: Self = Self {
        tag: "pre-restore",
        what: "restore",
        world: None,
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_kinds_follow_the_file_name_prefix() {
        assert_eq!(kind_of("manual_backup_manual_x.tar.gz"), "manual");
        assert_eq!(kind_of("native_backup_native_x.tar.gz"), "manual");
        assert_eq!(kind_of("auto_backup_auto_x.tar.gz"), "auto");
        assert_eq!(kind_of("pre_restore_pre-restore_x.tar.gz"), "safety");
    }

    #[test]
    fn include_lists_only_what_is_ticked() {
        let all = Include::flags(true, true, true);
        assert_eq!(all.list(), vec!["configs", "whitelist_bans", "mods"]);
        let none = Include::flags(false, false, false);
        assert!(none.list().is_empty());
        assert_eq!(
            Include::flags(false, true, false).list(),
            vec!["whitelist_bans"]
        );
    }
}
