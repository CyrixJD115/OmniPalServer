//! Game-build updates, run by the supervisor between stopping and launching
//! the game container: deciding whether a launch must update first
//! ([`plan`]), running the SteamCMD job ([`refresh`]), and the hand-off that
//! lets a stop cancel a running job or an API caller pass a one-time Steam
//! Guard code ([`UpdateControl`]).

use std::process::Stdio;
use std::time::Duration;

use omnipal_core::config::Config;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use super::console::Console;
use super::types::{LaunchContext, ServerSettings};
use crate::docker;
use crate::instances::container_name;
use crate::palworld::steam_update::{
    self, ATTEMPT_TIMEOUT_SECS, SteamLogin, UpdateJob, UpdateReport,
};
use crate::palworld::version;

/// SteamCMD attempts per run (the script backs off 45 s, then 90 s).
const ATTEMPTS: u32 = 3;
/// How old a "latest build" answer may be when deciding at start time.
const START_CHECK_MAX_AGE: Duration = Duration::from_secs(120);

/// Why a launch updates first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trigger {
    /// The update action (button, API, `opctl update`).
    Manual,
    /// `UpdatePolicy::on_start` found the installed build behind.
    OnStart,
    /// Nothing is installed yet.
    Install,
    /// `UpdatePolicy::auto` found a new build while the server was empty.
    Auto,
}

impl Trigger {
    fn as_str(self) -> &'static str {
        match self {
            Trigger::Manual => "manual",
            Trigger::OnStart => "on_start",
            Trigger::Install => "install",
            Trigger::Auto => "auto",
        }
    }
}

/// Shared between the manager (API side) and the supervisor: the running
/// job's cancel token and a Steam Guard code waiting for the next job.
#[derive(Default)]
pub struct UpdateControl {
    inner: std::sync::Mutex<ControlInner>,
}

#[derive(Default)]
struct ControlInner {
    cancel: CancellationToken,
    guard_code: Option<String>,
}

impl UpdateControl {
    /// Start a job: a fresh cancel token, and the pending guard code (taken,
    /// so it is used at most once).
    fn begin(&self) -> (CancellationToken, Option<String>) {
        let mut inner = self.inner.lock().expect("update control lock");
        inner.cancel = CancellationToken::new();
        (inner.cancel.clone(), inner.guard_code.take())
    }
    /// Cancel the running job, if any (a stop or kill was requested).
    pub fn cancel(&self) {
        self.inner
            .lock()
            .expect("update control lock")
            .cancel
            .cancel();
    }
    /// Hand a Steam Guard code to the next job.
    pub fn set_guard_code(&self, code: Option<String>) {
        self.inner.lock().expect("update control lock").guard_code = code;
    }
}

/// Decide whether this launch must update the game files first. `forced`
/// carries the trigger of an explicit update; otherwise a missing install
/// always installs, and `on_start` updates when a newer build is out. A
/// failed freshness check never blocks a start.
pub(super) async fn plan(
    ctx: &LaunchContext,
    settings: &ServerSettings,
    forced: Option<Trigger>,
    console: &Console,
) -> Option<Trigger> {
    let installed = version::installed(&ctx.paths.game);
    if installed.build_id.is_none() || !ctx.paths.server_exe_path().is_file() {
        return Some(Trigger::Install);
    }
    if forced.is_some() {
        return forced;
    }
    if !settings.updates.on_start {
        return None;
    }
    match version::latest_cached(START_CHECK_MAX_AGE).await {
        Ok(latest) => match version::is_stale(&installed, &latest) {
            Some(true) => {
                console
                    .publish(
                        format!(
                            "[LOCAL] A newer game build is out ({} installed, {} latest); \
                             updating before the server starts.",
                            installed.build_id.as_deref().unwrap_or("?"),
                            latest["build_id"].as_str().unwrap_or("?"),
                        ),
                        "panel",
                        false,
                    )
                    .await;
                Some(Trigger::OnStart)
            }
            _ => None,
        },
        Err(e) => {
            console
                .publish(
                    format!(
                        "[LOCAL] Could not check for a newer game build ({e:#}); starting the \
                         installed build."
                    ),
                    "panel",
                    false,
                )
                .await;
            None
        }
    }
}

/// The panel's uid/gid for the job, the same pair the game container gets.
fn job_identity() -> (u32, u32) {
    super::docker::panel_uid_gid()
}

/// Panel-private SteamCMD login cache of one instance (outside `game/`, so
/// the file APIs never expose it).
pub fn login_cache_dir(paths: &omnipal_core::paths::InstancePaths) -> std::path::PathBuf {
    paths.root.join("steamcmd-login")
}

/// Run the SteamCMD job and report. The game container must be down.
pub(super) async fn refresh(
    config: &Config,
    ctx: &LaunchContext,
    console: &Console,
    control: &UpdateControl,
    shutdown: &CancellationToken,
    trigger: Trigger,
) -> UpdateReport {
    let before = version::installed(&ctx.paths.game);
    let login = match (&ctx.palworld.steam_username, &ctx.palworld.steam_password) {
        (Some(u), Some(p)) => Some(SteamLogin {
            username: u.clone(),
            password: p.clone(),
        }),
        _ => None,
    };
    let (cancel, guard_code) = control.begin();
    // Panel shutdown ends the job too (its container would outlive us).
    let stop_on_shutdown = {
        let (cancel, shutdown) = (cancel.clone(), shutdown.clone());
        tokio::spawn(async move {
            tokio::select! {
                _ = shutdown.cancelled() => cancel.cancel(),
                _ = cancel.cancelled() => {}
            }
        })
    };
    let mut report = UpdateReport {
        at: chrono::Utc::now().to_rfc3339(),
        trigger: trigger.as_str().into(),
        ok: false,
        from_build: before.build_id.clone(),
        to_build: before.build_id.clone(),
        login: if login.is_some() {
            "steam_account"
        } else {
            "anonymous"
        }
        .into(),
        ..Default::default()
    };
    let result = run_job(config, ctx, console, &cancel, login.as_ref(), guard_code).await;
    stop_on_shutdown.abort();
    let after = version::installed(&ctx.paths.game);
    report.to_build = after.build_id.clone();
    match result {
        Ok(JobOutput { exit: Some(0), .. }) if after.build_id.is_some() => {
            report.ok = true;
        }
        Ok(out) => {
            let (error, hint, details) =
                steam_update::diagnose(&out.lines, out.exit, login.is_some());
            report.error = Some(if out.cancelled {
                steam_update::CANCELLED.into()
            } else {
                error
            });
            report.hint = hint;
            report.details = details;
        }
        Err(e) => {
            report.error = Some(format!("{e:#}"));
        }
    }
    console
        .publish(format!("[LOCAL] {}", report.summary()), "panel", false)
        .await;
    if let Some(hint) = &report.hint {
        console
            .publish(format!("[LOCAL] {hint}"), "panel", false)
            .await;
    }
    report
}

struct JobOutput {
    lines: Vec<String>,
    /// `None` when the job was killed (cancel or timeout).
    exit: Option<i32>,
    cancelled: bool,
}

async fn run_job(
    config: &Config,
    ctx: &LaunchContext,
    console: &Console,
    cancel: &CancellationToken,
    login: Option<&SteamLogin>,
    guard_code: Option<String>,
) -> anyhow::Result<JobOutput> {
    let image = ctx
        .docker
        .image
        .clone()
        .unwrap_or_else(|| config.docker_image.clone());
    docker::ensure_image(config, &image, console).await?;
    let cache = login_cache_dir(&ctx.paths);
    tokio::fs::create_dir_all(&cache).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(&cache, std::fs::Permissions::from_mode(0o700)).await;
    }
    tokio::fs::create_dir_all(&ctx.paths.game).await?;
    let (puid, pgid) = job_identity();
    let job = UpdateJob {
        container: format!("{}-steamcmd", container_name(&ctx.instance_id)),
        image,
        game_host: docker::host_side_path(&ctx.paths.game)
            .display()
            .to_string(),
        login_cache_host: docker::host_side_path(&cache).display().to_string(),
        puid,
        pgid,
        attempts: ATTEMPTS,
    };
    // A job left behind by a panel that died mid-update holds the name.
    docker::rm(&job.container).await;
    console
        .publish(
            format!(
                "[LOCAL] Updating the game files with SteamCMD ({} login, app {}). The game \
                 container stays down until this finishes.",
                if login.is_some() {
                    "Steam account"
                } else {
                    "anonymous"
                },
                version::APP_ID,
            ),
            "panel",
            false,
        )
        .await;
    let mut cmd = tokio::process::Command::new("docker");
    cmd.args(steam_update::docker_args(&job))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in steam_update::process_env(login, guard_code.as_deref()) {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn()?;
    let mut out = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let mut err = BufReader::new(child.stderr.take().expect("piped stderr")).lines();
    let deadline = tokio::time::sleep(Duration::from_secs(
        u64::from(ATTEMPTS) * (ATTEMPT_TIMEOUT_SECS + 180) + 300,
    ));
    tokio::pin!(deadline);
    let mut lines: Vec<String> = Vec::new();
    let mut last_progress: Option<std::time::Instant> = None;
    let (mut out_done, mut err_done) = (false, false);
    let mut cancelled = false;
    let mut timed_out = false;
    while !(out_done && err_done) {
        let line = tokio::select! {
            l = out.next_line(), if !out_done => match l { Ok(Some(l)) => l, _ => { out_done = true; continue } },
            l = err.next_line(), if !err_done => match l { Ok(Some(l)) => l, _ => { err_done = true; continue } },
            _ = cancel.cancelled() => { cancelled = true; break }
            _ = &mut deadline => { timed_out = true; break }
        };
        let line = steam_update::strip_ansi(line.trim_end_matches('\r'))
            .trim()
            .to_owned();
        if line.is_empty() {
            continue;
        }
        // SteamCMD prints progress about once a second; relay one every 15 s.
        if steam_update::is_progress_line(&line) {
            if last_progress.is_some_and(|t| t.elapsed() < Duration::from_secs(15)) {
                continue;
            }
            last_progress = Some(std::time::Instant::now());
        }
        console.publish(line.clone(), "steamcmd", false).await;
        lines.push(line);
        if lines.len() > 400 {
            lines.drain(..100);
        }
    }
    if cancelled || timed_out {
        // Killing the docker CLI leaves the container running: remove it.
        docker::rm(&job.container).await;
        let _ = child.kill().await;
        if timed_out {
            lines.push(format!("{} SteamCMD job timed out", steam_update::MARKER));
        }
        return Ok(JobOutput {
            lines,
            exit: None,
            cancelled,
        });
    }
    let status = child.wait().await?;
    Ok(JobOutput {
        lines,
        exit: status.code(),
        cancelled: false,
    })
}

/// Persist the last report next to the console lock state so it survives a
/// panel restart.
pub(super) async fn save_report(state_dir: &std::path::Path, report: &UpdateReport) {
    let Ok(text) = serde_json::to_vec_pretty(report) else {
        return;
    };
    if let Err(e) =
        omnipal_core::files::atomic_write(&state_dir.join("last_update.json"), &text).await
    {
        tracing::warn!(%e, "could not persist the update report");
    }
}

pub(super) fn load_report(state_dir: &std::path::Path) -> Option<UpdateReport> {
    let text = std::fs::read(state_dir.join("last_update.json")).ok()?;
    serde_json::from_slice(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_codes_are_used_once_and_cancel_hits_only_the_running_job() {
        let control = UpdateControl::default();
        control.set_guard_code(Some("ABCDE".into()));
        let (first, code) = control.begin();
        assert_eq!(code.as_deref(), Some("ABCDE"));
        control.cancel();
        assert!(first.is_cancelled());
        // The next job starts clean: no stale cancel, no reused code.
        let (second, code) = control.begin();
        assert!(code.is_none());
        assert!(!second.is_cancelled());
    }

    #[test]
    fn reports_round_trip_through_the_state_dir() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_report(dir.path()).is_none());
        let report = UpdateReport {
            at: "2026-12-15T00:00:00Z".into(),
            trigger: "manual".into(),
            ok: false,
            error: Some("Steam denied the depot manifest (Access Denied)".into()),
            ..Default::default()
        };
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(save_report(dir.path(), &report));
        assert_eq!(load_report(dir.path()), Some(report));
    }
}
