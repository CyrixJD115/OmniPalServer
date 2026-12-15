//! Game-build updates and Steam sign-in.
//!
//! - [`plan`]: whether a launch must update first.
//! - [`refresh`]: the update job the supervisor runs between stopping and
//!   launching the game container. SteamCMD for anonymous and saved-
//!   password logins; DepotDownloader for QR, one-time password, and the
//!   remembered sign-in.
//! - [`SteamSignIn`]: the panel-wide "Sign in with Steam" (QR or password +
//!   Steam Guard), run while servers keep running. It keeps only Steam's
//!   login token, never a password, and every instance's updates may use it.
//! - [`JobHub`]: the live state of a running job (log tail, the prompt it
//!   waits on, stdin for Steam Guard codes, cancel/abort) that the browser
//!   follows.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use omnipal_core::config::Config;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::console::Console;
use super::types::{LaunchContext, ServerSettings};
use crate::docker;
use crate::instances::container_name;
use crate::palworld::steam_dd::{self, Prompt};
use crate::palworld::steam_update::{
    self, ATTEMPT_TIMEOUT_SECS, SteamLogin, UpdateJob, UpdateReport,
};
use crate::palworld::version;

/// SteamCMD attempts per run (the script backs off 45 s, then 90 s).
const ATTEMPTS: u32 = 3;
/// How old a "latest build" answer may be when deciding at start time.
const START_CHECK_MAX_AGE: Duration = Duration::from_secs(120);
/// How long a QR code or Steam Guard prompt may go unanswered.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// DepotDownloader runs once (no retry loop): its overall budget.
const DD_TIMEOUT: Duration = Duration::from_secs(2 * 3600);
/// The report error of a job the user aborted from the update page: the
/// installed build is started, unlike a stop's [`steam_update::CANCELLED`].
pub const ABORTED: &str = "the update was aborted";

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

/// Which Steam login an update uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginChoice {
    /// The instance's saved account, else the remembered sign-in, else
    /// anonymous. What unattended updates use.
    Auto,
    Anonymous,
    /// The instance's saved account name + password (SteamCMD).
    Account,
    /// The panel's remembered Steam sign-in (DepotDownloader token).
    Session,
    /// Scan a QR code with the Steam app during this update.
    Qr {
        remember: bool,
    },
    /// Account name + password for this update only (Steam Guard codes are
    /// asked for in the browser); never stored.
    Password {
        username: String,
        password: String,
        remember: bool,
    },
}

/// What the next manual update was asked to do.
#[derive(Clone, Debug)]
pub struct UpdateRequest {
    pub login: LoginChoice,
    /// One-time Steam Guard code for the saved account (SteamCMD).
    pub guard_code: Option<String>,
}

/// A DepotDownloader login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DdLogin {
    Qr,
    Password(SteamLogin),
    /// The remembered sign-in, for this account.
    Session(String),
}

impl DdLogin {
    fn mode(&self) -> &'static str {
        match self {
            DdLogin::Qr => "qr",
            DdLogin::Password(_) => "password",
            DdLogin::Session(_) => "session",
        }
    }
    /// The account DepotDownloader logs into, when known up front.
    fn account(&self) -> Option<&str> {
        match self {
            DdLogin::Qr => None,
            DdLogin::Password(l) => Some(&l.username),
            DdLogin::Session(a) => Some(a),
        }
    }
}

/// A login resolved against what is configured.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Resolved {
    SteamCmd(Option<SteamLogin>),
    Dd {
        login: DdLogin,
        remember: bool,
        /// A person is watching and may answer prompts.
        attended: bool,
    },
}

impl Resolved {
    /// Reads or writes the panel-wide sign-in store (the remembered Steam
    /// token). Only such jobs get it mounted, and they always run the
    /// panel's own image, never an instance's custom one.
    fn uses_session_store(&self) -> bool {
        matches!(
            self,
            Resolved::Dd {
                login: DdLogin::Session(_),
                ..
            } | Resolved::Dd { remember: true, .. }
        )
    }

    /// The report's `login` value.
    fn label(&self) -> &'static str {
        match self {
            Resolved::SteamCmd(None) => "anonymous",
            Resolved::SteamCmd(Some(_)) => "steam_account",
            Resolved::Dd {
                login: DdLogin::Session(_),
                ..
            } => "steam_signin",
            Resolved::Dd {
                login: DdLogin::Qr, ..
            } => "qr",
            Resolved::Dd {
                login: DdLogin::Password(_),
                ..
            } => "password",
        }
    }
}

fn resolve_login(
    choice: &LoginChoice,
    saved: Option<SteamLogin>,
    session: Option<SessionInfo>,
) -> Result<Resolved, String> {
    Ok(match choice {
        LoginChoice::Auto => match (saved, session) {
            (Some(s), _) => Resolved::SteamCmd(Some(s)),
            (None, Some(s)) => Resolved::Dd {
                login: DdLogin::Session(s.account),
                remember: true,
                attended: false,
            },
            (None, None) => Resolved::SteamCmd(None),
        },
        LoginChoice::Anonymous => Resolved::SteamCmd(None),
        LoginChoice::Account => Resolved::SteamCmd(Some(
            saved.ok_or("this instance has no saved Steam account (Instances › Edit)")?,
        )),
        LoginChoice::Session => Resolved::Dd {
            login: DdLogin::Session(
                session
                    .ok_or("nobody is signed in to Steam on this panel (Settings › Game Updates)")?
                    .account,
            ),
            remember: true,
            attended: true,
        },
        LoginChoice::Qr { remember } => Resolved::Dd {
            login: DdLogin::Qr,
            remember: *remember,
            attended: true,
        },
        LoginChoice::Password {
            username,
            password,
            remember,
        } => Resolved::Dd {
            login: DdLogin::Password(SteamLogin {
                username: username.clone(),
                password: password.clone(),
            }),
            remember: *remember,
            attended: true,
        },
    })
}

// ---------------------------------------------------------------------------
// Live job state

/// What the browser sees of a job while (and after) it runs.
#[derive(Clone, Debug, Default, Serialize)]
pub struct LiveJob {
    /// `update` | `signin`; empty before the first job.
    pub kind: String,
    pub running: bool,
    /// The login in use (see `UpdateReport::login`).
    pub login: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// What the job waits for from a person, if anything.
    pub prompt: Option<Prompt>,
    /// The job's recent output (no QR art, no codes).
    pub lines: Vec<String>,
    pub ok: Option<bool>,
    /// One-line outcome when finished.
    pub outcome: Option<String>,
}

#[derive(Default)]
struct HubInner {
    live: LiveJob,
    cancel: CancellationToken,
    aborted: bool,
    stdin: Option<mpsc::UnboundedSender<String>>,
}

/// Live state of one job slot (an instance's update, or the panel's
/// sign-in), shared by the runner and the API.
#[derive(Default)]
pub struct JobHub {
    inner: std::sync::Mutex<HubInner>,
}

impl JobHub {
    fn lock(&self) -> std::sync::MutexGuard<'_, HubInner> {
        self.inner.lock().expect("job hub lock")
    }
    /// Start a job: fresh state, cancel token, and stdin channel.
    fn begin(
        &self,
        kind: &str,
        login: &str,
    ) -> (CancellationToken, mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut inner = self.lock();
        inner.cancel = CancellationToken::new();
        inner.aborted = false;
        inner.stdin = Some(tx);
        inner.live = LiveJob {
            kind: kind.into(),
            running: true,
            login: login.into(),
            started_at: Some(chrono::Utc::now().to_rfc3339()),
            ..Default::default()
        };
        (inner.cancel.clone(), rx)
    }
    fn push_line(&self, line: &str) {
        let mut inner = self.lock();
        inner.live.lines.push(line.to_owned());
        let excess = inner.live.lines.len().saturating_sub(80);
        inner.live.lines.drain(..excess);
    }
    fn set_prompt(&self, prompt: Option<Prompt>) {
        self.lock().live.prompt = prompt;
    }
    fn prompt(&self) -> Option<Prompt> {
        self.lock().live.prompt.clone()
    }
    fn finish(&self, ok: bool, outcome: String) {
        let mut inner = self.lock();
        inner.live.running = false;
        inner.live.prompt = None;
        inner.live.ok = Some(ok);
        inner.live.outcome = Some(outcome);
        inner.live.finished_at = Some(chrono::Utc::now().to_rfc3339());
        inner.stdin = None;
    }
    pub fn snapshot(&self) -> LiveJob {
        self.lock().live.clone()
    }
    pub fn is_running(&self) -> bool {
        self.lock().live.running
    }
    /// Answer the pending Steam Guard prompt.
    pub fn input(&self, code: &str) -> anyhow::Result<()> {
        let code = code.trim();
        anyhow::ensure!(
            !code.is_empty() && code.len() <= 16 && code.chars().all(|c| c.is_ascii_alphanumeric()),
            "a Steam Guard code is letters and digits"
        );
        let mut inner = self.lock();
        anyhow::ensure!(
            inner.live.prompt.as_ref().is_some_and(|p| p.kind == "code"),
            "the job is not waiting for a Steam Guard code"
        );
        let tx = inner
            .stdin
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no job is running"))?;
        tx.send(code.to_uppercase())
            .map_err(|_| anyhow::anyhow!("the job has ended"))?;
        inner.live.prompt = None;
        Ok(())
    }
    /// End the job; the caller decides what follows (a stop: stay down).
    pub fn cancel(&self) {
        self.lock().cancel.cancel();
    }
    /// End the job as a failed update (the installed build is started).
    pub fn abort(&self) {
        let mut inner = self.lock();
        if inner.live.running {
            inner.aborted = true;
            inner.cancel.cancel();
        }
    }
    fn aborted(&self) -> bool {
        self.lock().aborted
    }
}

/// Shared between the manager (API side) and the supervisor: the live job
/// and the login the next manual update was asked to use.
#[derive(Default)]
pub struct UpdateControl {
    pub hub: JobHub,
    request: std::sync::Mutex<Option<UpdateRequest>>,
}

impl UpdateControl {
    pub fn set_request(&self, request: Option<UpdateRequest>) {
        *self.request.lock().expect("update request lock") = request;
    }
    fn take_request(&self) -> Option<UpdateRequest> {
        self.request.lock().expect("update request lock").take()
    }
    /// A stop or kill: end the job, the server stays down.
    pub fn cancel(&self) {
        self.hub.cancel();
    }
}

// ---------------------------------------------------------------------------
// Steam sign-in store

/// The panel-wide Steam sign-in store: DepotDownloader's remembered login
/// token plus `session.json`. Panel-private (outside every instance's files).
pub fn session_store(config: &Config) -> PathBuf {
    config.data_dir.join("steam-session")
}

/// Who is signed in to Steam on this panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub account: String,
    /// RFC 3339.
    pub saved_at: String,
    /// `qr` | `password`
    pub via: String,
}

pub fn session_info(store: &Path) -> Option<SessionInfo> {
    let text = std::fs::read(store.join("session.json")).ok()?;
    serde_json::from_slice(&text).ok()
}

async fn save_session(store: &Path, info: &SessionInfo) {
    match serde_json::to_vec_pretty(info) {
        Ok(text) => {
            if let Err(e) =
                omnipal_core::files::atomic_write(&store.join("session.json"), &text).await
            {
                tracing::warn!(%e, "could not record the Steam sign-in");
            }
        }
        Err(e) => tracing::warn!(%e, "could not encode the Steam sign-in"),
    }
}

/// Sign out: delete the remembered token and the record.
pub async fn forget_session(store: &Path) -> anyhow::Result<()> {
    for p in [store.join("home"), store.join("signin-cache")] {
        if tokio::fs::try_exists(&p).await.unwrap_or(false) {
            tokio::fs::remove_dir_all(&p).await?;
        }
    }
    let record = store.join("session.json");
    if tokio::fs::try_exists(&record).await.unwrap_or(false) {
        tokio::fs::remove_file(&record).await?;
    }
    Ok(())
}

async fn private_dir(path: &Path) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(path).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).await;
    }
    Ok(())
}

/// A stable DepotDownloader LogonID per job slot: Steam drops a session
/// when another one with the same id logs in, so concurrent jobs differ.
fn login_id(slot: &str) -> u32 {
    // FNV-1a
    slot.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

// ---------------------------------------------------------------------------
// Planning and the update job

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

/// Panel-private SteamCMD login cache of one instance (outside `game/`, so
/// the file APIs never expose it).
pub fn login_cache_dir(paths: &omnipal_core::paths::InstancePaths) -> PathBuf {
    paths.root.join("steamcmd-login")
}

/// Run the update job and report. The game container must be down.
pub(super) async fn refresh(
    config: &Config,
    ctx: &LaunchContext,
    console: &Console,
    control: &UpdateControl,
    shutdown: &CancellationToken,
    trigger: Trigger,
) -> UpdateReport {
    let before = version::installed(&ctx.paths.game);
    let request = control.take_request();
    let saved = match (&ctx.palworld.steam_username, &ctx.palworld.steam_password) {
        (Some(u), Some(p)) => Some(SteamLogin {
            username: u.clone(),
            password: p.clone(),
        }),
        _ => None,
    };
    let store = session_store(config);
    let choice = request
        .as_ref()
        .map_or(LoginChoice::Auto, |r| r.login.clone());
    let mut report = UpdateReport {
        at: chrono::Utc::now().to_rfc3339(),
        trigger: trigger.as_str().into(),
        ok: false,
        from_build: before.build_id.clone(),
        to_build: before.build_id.clone(),
        ..Default::default()
    };
    let resolved = match resolve_login(&choice, saved, session_info(&store)) {
        Ok(r) => r,
        Err(e) => {
            report.login = "none".into();
            report.error = Some(e);
            control.hub.begin("update", "none");
            control.hub.finish(false, report.summary());
            publish_report(console, &report).await;
            return report;
        }
    };
    report.login = resolved.label().into();
    let (cancel, stdin_rx) = control.hub.begin("update", resolved.label());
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
    let guard_code = request.and_then(|r| r.guard_code);
    let result = run_update_job(
        config,
        ctx,
        console,
        &control.hub,
        &cancel,
        stdin_rx,
        &resolved,
        guard_code,
    )
    .await;
    stop_on_shutdown.abort();
    let dd = matches!(resolved, Resolved::Dd { .. });
    match result {
        Ok(out) if out.succeeded(dd) => {
            if let Resolved::Dd {
                login, remember, ..
            } = &resolved
            {
                record_dd_install(ctx, &out.lines).await;
                if *remember && !matches!(login, DdLogin::Session(_)) {
                    remember_session(&store, login, out.account.as_deref()).await;
                }
            }
            let after = version::installed(&ctx.paths.game);
            report.to_build = after.build_id.clone();
            report.ok = after.build_id.is_some();
            if !report.ok {
                report.error = Some("the download finished but no build id was recorded".into());
            }
        }
        Ok(out) => {
            let (error, hint, details) = steam_update::diagnose(
                &out.lines,
                out.exit,
                !matches!(resolved, Resolved::SteamCmd(None)),
            );
            report.error = Some(if control.hub.aborted() {
                ABORTED.into()
            } else if out.cancelled {
                steam_update::CANCELLED.into()
            } else if let Some(reason) = out.reason {
                reason
            } else {
                error
            });
            report.hint = hint;
            report.details = details;
        }
        Err(e) => report.error = Some(format!("{e:#}")),
    }
    control.hub.finish(report.ok, report.summary());
    publish_report(console, &report).await;
    report
}

async fn publish_report(console: &Console, report: &UpdateReport) {
    console
        .publish(format!("[LOCAL] {}", report.summary()), "panel", false)
        .await;
    if let Some(hint) = &report.hint {
        console
            .publish(format!("[LOCAL] {hint}"), "panel", false)
            .await;
    }
}

/// DepotDownloader writes no appmanifest: record the build (the latest
/// public one it just downloaded) and the depot manifests it reported.
async fn record_dd_install(ctx: &LaunchContext, lines: &[String]) {
    let latest = version::latest_cached(Duration::from_secs(300)).await.ok();
    let build = latest
        .as_ref()
        .and_then(|l| l["build_id"].as_str().map(str::to_owned));
    let path = ctx
        .paths
        .game
        .join("steamapps")
        .join(format!("appmanifest_{}.acf", version::APP_ID));
    let existing = tokio::fs::read_to_string(&path).await.ok();
    let text = steam_dd::patch_acf(
        existing.as_deref(),
        build.as_deref(),
        &steam_dd::installed_manifests(lines),
        chrono::Utc::now().timestamp(),
    );
    if let Some(dir) = path.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    if let Err(e) = omnipal_core::files::atomic_write(&path, text.as_bytes()).await {
        tracing::warn!(%e, "could not record the DepotDownloader install");
    }
}

async fn remember_session(store: &Path, login: &DdLogin, scanned: Option<&str>) {
    let Some(account) = scanned.or(login.account()) else {
        return;
    };
    save_session(
        store,
        &SessionInfo {
            account: account.to_owned(),
            saved_at: chrono::Utc::now().to_rfc3339(),
            via: login.mode().into(),
        },
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn run_update_job(
    config: &Config,
    ctx: &LaunchContext,
    console: &Console,
    hub: &JobHub,
    cancel: &CancellationToken,
    stdin_rx: mpsc::UnboundedReceiver<String>,
    resolved: &Resolved,
    guard_code: Option<String>,
) -> anyhow::Result<JobOutput> {
    let with_session = resolved.uses_session_store();
    let image = if with_session {
        config.docker_image.clone()
    } else {
        ctx.docker
            .image
            .clone()
            .unwrap_or_else(|| config.docker_image.clone())
    };
    docker::ensure_image(config, &image, console).await?;
    let cache = login_cache_dir(&ctx.paths);
    private_dir(&cache).await?;
    let store = session_store(config);
    let session_host = if with_session {
        private_dir(&store).await?;
        Some(docker::host_side_path(&store).display().to_string())
    } else {
        None
    };
    tokio::fs::create_dir_all(&ctx.paths.game).await?;
    let (puid, pgid) = super::docker::panel_uid_gid();
    let container = format!("{}-steamcmd", container_name(&ctx.instance_id));
    let (script, login, settings, interactive, attended, deadline, what) = match resolved {
        Resolved::SteamCmd(account) => (
            steam_update::steamcmd_script(),
            account.clone(),
            vec![],
            false,
            false,
            Duration::from_secs(u64::from(ATTEMPTS) * (ATTEMPT_TIMEOUT_SECS + 180) + 300),
            format!(
                "SteamCMD, {} login",
                if account.is_some() {
                    "saved Steam account"
                } else {
                    "anonymous"
                }
            ),
        ),
        Resolved::Dd {
            login,
            remember,
            attended,
        } => (
            steam_dd::dd_script(),
            match login {
                DdLogin::Password(l) => Some(l.clone()),
                DdLogin::Session(a) => Some(SteamLogin {
                    username: a.clone(),
                    password: String::new(),
                }),
                DdLogin::Qr => None,
            },
            vec![
                ("OMNIPAL_DD_MODE".to_owned(), "update".to_owned()),
                ("OMNIPAL_DD_LOGIN".into(), login.mode().into()),
                (
                    "OMNIPAL_REMEMBER".into(),
                    if *remember { "1" } else { "0" }.into(),
                ),
                (
                    "OMNIPAL_LOGINID".into(),
                    login_id(&ctx.instance_id).to_string(),
                ),
            ],
            *attended,
            *attended,
            DD_TIMEOUT,
            format!(
                "DepotDownloader, {} login",
                match login {
                    DdLogin::Qr => "Steam QR",
                    DdLogin::Password(_) => "one-time password",
                    DdLogin::Session(_) => "remembered Steam sign-in",
                }
            ),
        ),
    };
    let job = UpdateJob {
        container,
        image,
        game_host: Some(
            docker::host_side_path(&ctx.paths.game)
                .display()
                .to_string(),
        ),
        login_cache_host: docker::host_side_path(&cache).display().to_string(),
        session_host,
        puid,
        pgid,
        attempts: ATTEMPTS,
        interactive,
        settings,
    };
    console
        .publish(
            format!(
                "[LOCAL] Updating the game files ({what}, app {}). The game container stays \
                 down until this finishes.",
                version::APP_ID,
            ),
            "panel",
            false,
        )
        .await;
    let env = steam_update::process_env(script, login.as_ref(), guard_code.as_deref());
    run_container(RunSpec {
        job,
        env,
        hub,
        console: Some(console),
        cancel,
        stdin_rx,
        attended,
        deadline,
    })
    .await
}

// ---------------------------------------------------------------------------
// The container runner

struct RunSpec<'a> {
    job: UpdateJob,
    env: Vec<(String, String)>,
    hub: &'a JobHub,
    console: Option<&'a Console>,
    cancel: &'a CancellationToken,
    stdin_rx: mpsc::UnboundedReceiver<String>,
    /// A person may answer prompts; unattended jobs end at the first one.
    attended: bool,
    deadline: Duration,
}

struct JobOutput {
    lines: Vec<String>,
    /// `None` when the job was ended (cancel, timeout, unanswerable prompt).
    exit: Option<i32>,
    cancelled: bool,
    /// Why the runner ended the job itself.
    reason: Option<String>,
    /// The account a QR scan logged into.
    account: Option<String>,
}

impl JobOutput {
    fn succeeded(&self, dd: bool) -> bool {
        self.exit == Some(0) && !(dd && steam_dd::output_failed(&self.lines))
    }
}

/// Parses job output: QR art into a prompt, Steam Guard prompts, the
/// scanned account; relays the rest to the hub and the console.
struct OutputState<'a> {
    hub: &'a JobHub,
    console: Option<&'a Console>,
    attended: bool,
    lines: Vec<String>,
    qr_rows: Option<Vec<String>>,
    qr_announced: bool,
    prompt_since: Option<Instant>,
    last_progress: Option<Instant>,
    account: Option<String>,
    /// Set when the job must end now (with this reason).
    stop: Option<String>,
}

impl OutputState<'_> {
    async fn publish(&mut self, line: &str) {
        self.hub.push_line(line);
        if let Some(c) = self.console {
            c.publish(line.to_owned(), "steamcmd", false).await;
        }
        self.lines.push(line.to_owned());
        let excess = self.lines.len().saturating_sub(400);
        self.lines.drain(..excess);
    }

    async fn line(&mut self, raw: &str) {
        let raw = steam_update::strip_ansi(raw.trim_end_matches('\r'));
        if let Some(rows) = self.qr_rows.as_mut() {
            if steam_dd::is_qr_row(&raw) {
                rows.push(raw);
                return;
            }
            let rows = self.qr_rows.take().unwrap_or_default();
            if let Some(matrix) = steam_dd::qr_matrix(&rows) {
                self.hub.set_prompt(Some(Prompt {
                    kind: "qr".into(),
                    message: "Scan this with the Steam app: Steam Guard › Scan a QR code. It \
                              refreshes on its own."
                        .into(),
                    code_kind: None,
                    qr: Some(matrix),
                }));
                self.prompt_since.get_or_insert_with(Instant::now);
                if !self.qr_announced {
                    self.qr_announced = true;
                    self.publish("[LOCAL] Waiting for the Steam QR code to be scanned (shown in the update dialog).").await;
                }
                if !self.attended {
                    self.stop = Some(
                        "Steam asked for a QR scan, but nobody is watching this update".into(),
                    );
                }
            }
        }
        let line = raw.trim();
        if steam_dd::starts_qr(line) {
            self.qr_rows = Some(Vec::new());
            return;
        }
        // Stray QR art never reaches the log.
        if line.is_empty() || (steam_dd::is_qr_row(&raw) && raw.contains('█')) {
            return;
        }
        if let Some(prompt) = steam_dd::detect_prompt(line) {
            self.publish(line).await;
            if prompt.kind == "password" {
                self.stop = Some("the remembered Steam sign-in was rejected or has expired".into());
            } else if !self.attended {
                self.stop = Some(format!(
                    "Steam asked for {} during an unattended update",
                    if prompt.kind == "code" {
                        "a Steam Guard code"
                    } else {
                        "a sign-in confirmation"
                    }
                ));
            } else {
                self.hub.set_prompt(Some(prompt));
                self.prompt_since.get_or_insert_with(Instant::now);
            }
            return;
        }
        if steam_dd::clears_prompt(line) {
            self.hub.set_prompt(None);
            self.prompt_since = None;
        }
        if let Some(a) = steam_dd::qr_account(line) {
            self.account = Some(a);
        }
        // SteamCMD prints progress about once a second; relay one every 15 s.
        if steam_update::is_progress_line(line) {
            if self
                .last_progress
                .is_some_and(|t| t.elapsed() < Duration::from_secs(15))
            {
                return;
            }
            self.last_progress = Some(Instant::now());
        }
        self.publish(line).await;
    }

    /// An unterminated chunk: DepotDownloader prints its prompts without a
    /// newline and then waits.
    async fn partial(&mut self, pending: &mut String) {
        if steam_dd::detect_prompt(pending).is_some() {
            let text = std::mem::take(pending);
            self.line(&text).await;
        }
    }
}

async fn run_container(spec: RunSpec<'_>) -> anyhow::Result<JobOutput> {
    let RunSpec {
        job,
        env,
        hub,
        console,
        cancel,
        mut stdin_rx,
        attended,
        deadline,
    } = spec;
    // A job left behind by a panel that died mid-run holds the name.
    docker::rm(&job.container).await;
    let mut cmd = tokio::process::Command::new("docker");
    cmd.args(steam_update::docker_args(&job))
        .stdin(if job.interactive {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn()?;
    let mut stdin = child.stdin.take();
    let mut out = child.stdout.take().expect("piped stdout");
    let mut err = BufReader::new(child.stderr.take().expect("piped stderr")).lines();
    let deadline = tokio::time::sleep(deadline);
    tokio::pin!(deadline);
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut state = OutputState {
        hub,
        console,
        attended,
        lines: Vec::new(),
        qr_rows: None,
        qr_announced: false,
        prompt_since: None,
        last_progress: None,
        account: None,
        stop: None,
    };
    let mut buf = vec![0u8; 8192];
    let mut pending = String::new();
    let (mut out_done, mut err_done) = (false, false);
    let mut cancelled = false;
    while !(out_done && err_done) && state.stop.is_none() {
        tokio::select! {
            n = out.read(&mut buf), if !out_done => match n {
                Ok(0) | Err(_) => {
                    out_done = true;
                    if !pending.is_empty() {
                        let text = std::mem::take(&mut pending);
                        state.line(&text).await;
                    }
                }
                Ok(n) => {
                    pending.push_str(&String::from_utf8_lossy(&buf[..n]));
                    while let Some(at) = pending.find('\n') {
                        let line: String = pending.drain(..=at).collect();
                        state.line(line.trim_end_matches('\n')).await;
                    }
                    state.partial(&mut pending).await;
                }
            },
            l = err.next_line(), if !err_done => match l {
                Ok(Some(l)) => state.line(&l).await,
                _ => err_done = true,
            },
            code = stdin_rx.recv() => {
                if let (Some(code), Some(pipe)) = (code, stdin.as_mut()) {
                    let _ = pipe.write_all(format!("{code}\n").as_bytes()).await;
                    let _ = pipe.flush().await;
                    state.prompt_since = None;
                    state.publish("[LOCAL] Steam Guard code sent.").await;
                }
            }
            _ = tick.tick() => {
                if state.prompt_since.is_some_and(|t| t.elapsed() > PROMPT_TIMEOUT) && hub.prompt().is_some() {
                    state.stop = Some("nobody answered Steam's sign-in prompt within 5 minutes".into());
                }
            }
            _ = cancel.cancelled() => { cancelled = true; break }
            _ = &mut deadline => {
                state.stop = Some("the job ran past its time limit".into());
            }
        }
    }
    if cancelled || state.stop.is_some() {
        // Killing the docker CLI leaves the container running: remove it.
        docker::rm(&job.container).await;
        let _ = child.kill().await;
        return Ok(JobOutput {
            lines: state.lines,
            exit: None,
            cancelled,
            reason: state.stop,
            account: state.account,
        });
    }
    let status = child.wait().await?;
    Ok(JobOutput {
        lines: state.lines,
        exit: status.code(),
        cancelled: false,
        reason: None,
        account: state.account,
    })
}

// ---------------------------------------------------------------------------
// Panel-wide Steam sign-in

/// "Sign in with Steam" for the whole panel, run while servers keep
/// running: DepotDownloader logs in (QR or password + Steam Guard), checks
/// it can fetch the current build's manifests, and remembers only Steam's
/// login token.
pub struct SteamSignIn {
    config: Arc<Config>,
    pub hub: JobHub,
}

impl SteamSignIn {
    pub fn new(config: Arc<Config>) -> Arc<Self> {
        Arc::new(Self {
            config,
            hub: JobHub::default(),
        })
    }

    pub fn store(&self) -> PathBuf {
        session_store(&self.config)
    }

    /// Who is signed in, if anyone.
    pub fn session(&self) -> Option<SessionInfo> {
        session_info(&self.store())
    }

    /// Start a sign-in (QR or password); follow it through [`Self::hub`].
    pub fn start(self: &Arc<Self>, login: DdLogin) -> anyhow::Result<()> {
        anyhow::ensure!(!self.hub.is_running(), "a Steam sign-in is already running");
        anyhow::ensure!(
            !matches!(login, DdLogin::Session(_)),
            "sign in with a QR code or a password"
        );
        let (cancel, stdin_rx) = self.hub.begin("signin", login.mode());
        let me = self.clone();
        tokio::spawn(async move {
            let (ok, outcome) = match me.run(&login, &cancel, stdin_rx).await {
                Ok(account) => (true, format!("Signed in to Steam as {account}")),
                Err(e) => (false, format!("Steam sign-in failed: {e:#}")),
            };
            me.hub.finish(ok, outcome);
        });
        Ok(())
    }

    async fn run(
        &self,
        login: &DdLogin,
        cancel: &CancellationToken,
        stdin_rx: mpsc::UnboundedReceiver<String>,
    ) -> anyhow::Result<String> {
        let image = self.config.docker_image.clone();
        let present = tokio::process::Command::new("docker")
            .args(["image", "inspect", &image])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .is_ok_and(|s| s.success());
        anyhow::ensure!(
            present,
            "the game image {image} is not built yet; start an instance once first"
        );
        let store = self.store();
        private_dir(&store).await?;
        let cache = store.join("signin-cache");
        private_dir(&cache).await?;
        let (puid, pgid) = super::docker::panel_uid_gid();
        let job = UpdateJob {
            container: "omnipal-steam-signin".into(),
            image,
            game_host: None,
            login_cache_host: docker::host_side_path(&cache).display().to_string(),
            session_host: Some(docker::host_side_path(&store).display().to_string()),
            puid,
            pgid,
            attempts: 1,
            interactive: true,
            settings: vec![
                ("OMNIPAL_DD_MODE".into(), "signin".into()),
                ("OMNIPAL_DD_LOGIN".into(), login.mode().into()),
                ("OMNIPAL_REMEMBER".into(), "1".into()),
                (
                    "OMNIPAL_LOGINID".into(),
                    login_id("panel-signin").to_string(),
                ),
            ],
        };
        let creds = match login {
            DdLogin::Password(l) => Some(l.clone()),
            _ => None,
        };
        let env = steam_update::process_env(steam_dd::dd_script(), creds.as_ref(), None);
        let out = run_container(RunSpec {
            job,
            env,
            hub: &self.hub,
            console: None,
            cancel,
            stdin_rx,
            attended: true,
            deadline: Duration::from_secs(15 * 60),
        })
        .await?;
        if !out.succeeded(true) {
            if out.cancelled {
                anyhow::bail!("cancelled");
            }
            let (error, hint, _) = steam_update::diagnose(&out.lines, out.exit, true);
            let reason = out.reason.unwrap_or(error);
            anyhow::bail!(
                "{reason}{}",
                hint.map(|h| format!(" — {h}")).unwrap_or_default()
            );
        }
        let account = out
            .account
            .or_else(|| login.account().map(str::to_owned))
            .ok_or_else(|| anyhow::anyhow!("Steam did not say which account signed in"))?;
        save_session(
            &store,
            &SessionInfo {
                account: account.clone(),
                saved_at: chrono::Utc::now().to_rfc3339(),
                via: login.mode().into(),
            },
        )
        .await;
        Ok(account)
    }

    /// Sign out of Steam on this panel.
    pub async fn forget(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.hub.is_running(),
            "a Steam sign-in is running; cancel it first"
        );
        forget_session(&self.store()).await
    }
}

// ---------------------------------------------------------------------------
// The last report

/// Persist the last report next to the console lock state so it survives a
/// panel restart.
pub(super) async fn save_report(state_dir: &Path, report: &UpdateReport) {
    let Ok(text) = serde_json::to_vec_pretty(report) else {
        return;
    };
    if let Err(e) =
        omnipal_core::files::atomic_write(&state_dir.join("last_update.json"), &text).await
    {
        tracing::warn!(%e, "could not persist the update report");
    }
}

pub(super) fn load_report(state_dir: &Path) -> Option<UpdateReport> {
    let text = std::fs::read(state_dir.join("last_update.json")).ok()?;
    serde_json::from_slice(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> Option<SteamLogin> {
        Some(SteamLogin {
            username: "u".into(),
            password: "p".into(),
        })
    }
    fn session() -> Option<SessionInfo> {
        Some(SessionInfo {
            account: "palfan".into(),
            saved_at: "now".into(),
            via: "qr".into(),
        })
    }

    #[test]
    fn auto_prefers_the_saved_account_then_the_sign_in_then_anonymous() {
        assert_eq!(
            resolve_login(&LoginChoice::Auto, saved(), session()).unwrap(),
            Resolved::SteamCmd(saved())
        );
        let r = resolve_login(&LoginChoice::Auto, None, session()).unwrap();
        assert_eq!(r.label(), "steam_signin");
        // Unattended: a prompt ends the job instead of waiting forever.
        assert!(matches!(
            r,
            Resolved::Dd {
                attended: false,
                ..
            }
        ));
        assert_eq!(
            resolve_login(&LoginChoice::Auto, None, None).unwrap(),
            Resolved::SteamCmd(None)
        );
    }

    #[test]
    fn only_sign_in_jobs_touch_the_session_store() {
        let anon = resolve_login(&LoginChoice::Anonymous, None, session()).unwrap();
        let saved_acc = resolve_login(&LoginChoice::Account, saved(), session()).unwrap();
        let throwaway = resolve_login(&LoginChoice::Qr { remember: false }, None, None).unwrap();
        let kept = resolve_login(&LoginChoice::Qr { remember: true }, None, None).unwrap();
        let signin = resolve_login(&LoginChoice::Session, None, session()).unwrap();
        assert!(!anon.uses_session_store());
        assert!(!saved_acc.uses_session_store());
        assert!(!throwaway.uses_session_store());
        assert!(kept.uses_session_store());
        assert!(signin.uses_session_store());
    }

    #[test]
    fn explicit_choices_need_what_they_name() {
        assert!(resolve_login(&LoginChoice::Account, None, session()).is_err());
        assert!(resolve_login(&LoginChoice::Session, saved(), None).is_err());
        let qr = resolve_login(&LoginChoice::Qr { remember: false }, None, None).unwrap();
        assert_eq!(qr.label(), "qr");
        assert!(matches!(
            qr,
            Resolved::Dd {
                remember: false,
                attended: true,
                ..
            }
        ));
    }

    #[test]
    fn codes_reach_stdin_only_while_a_code_is_asked_for() {
        let hub = JobHub::default();
        assert!(hub.input("ABCDE").is_err(), "no job");
        let (_cancel, mut rx) = hub.begin("update", "password");
        assert!(hub.input("ABCDE").is_err(), "no prompt yet");
        hub.set_prompt(steam_dd::detect_prompt(
            "STEAM GUARD! Please enter your 2-factor auth code from your authenticator app: ",
        ));
        assert!(hub.input("ab cd").is_err(), "spaces are not a code");
        hub.input("abcde").unwrap();
        assert_eq!(rx.try_recv().unwrap(), "ABCDE");
        assert!(hub.snapshot().prompt.is_none(), "answered");
    }

    #[test]
    fn abort_marks_the_job_and_cancel_hits_only_the_running_one() {
        let hub = JobHub::default();
        let (first, _rx) = hub.begin("update", "anonymous");
        hub.abort();
        assert!(first.is_cancelled() && hub.aborted());
        hub.finish(false, "x".into());
        let (second, _rx) = hub.begin("update", "anonymous");
        assert!(!second.is_cancelled() && !hub.aborted());
        hub.finish(true, "ok".into());
        hub.abort();
        assert!(!hub.aborted(), "abort after the end is a no-op");
    }

    #[test]
    fn requests_are_used_once() {
        let control = UpdateControl::default();
        control.set_request(Some(UpdateRequest {
            login: LoginChoice::Qr { remember: true },
            guard_code: None,
        }));
        assert!(control.take_request().is_some());
        assert!(control.take_request().is_none());
    }

    fn qr_art(seed: usize) -> Vec<String> {
        let mut rows = vec![" ".repeat(20)];
        for y in 0..3 {
            rows.push(format!(
                "    {}",
                (0..3)
                    .map(|x| if (x + y + seed).is_multiple_of(2) {
                        "██"
                    } else {
                        "  "
                    })
                    .collect::<String>()
            ));
        }
        rows.push(" ".repeat(20));
        rows
    }

    #[tokio::test]
    async fn output_becomes_qr_and_code_prompts_without_leaking_art() {
        let hub = JobHub::default();
        let (_cancel, _rx) = hub.begin("signin", "qr");
        let mut st = OutputState {
            hub: &hub,
            console: None,
            attended: true,
            lines: Vec::new(),
            qr_rows: None,
            qr_announced: false,
            prompt_since: None,
            last_progress: None,
            account: None,
            stop: None,
        };
        st.line("Logging in with QR code...").await;
        st.line("Use the Steam Mobile App to sign in with this QR code:")
            .await;
        for r in qr_art(0) {
            st.line(&r).await;
        }
        st.line("").await;
        let first = hub.prompt().expect("qr prompt");
        assert_eq!(first.kind, "qr");
        assert_eq!(first.qr.as_deref().unwrap(), ["101", "010", "101"]);
        // A refresh replaces the code.
        st.line("").await;
        st.line("The QR code has changed:").await;
        for r in qr_art(1) {
            st.line(&r).await;
        }
        st.line("").await;
        assert_eq!(hub.prompt().unwrap().qr.unwrap(), ["010", "101", "010"]);
        assert!(
            st.lines.iter().all(|l| !l.contains('█')),
            "no art in the log"
        );
        // Scanned: the prompt clears and the account is read.
        st.line("Success! Next time you can login with -username palfan -remember-password instead of -qr.").await;
        assert!(hub.prompt().is_none());
        assert_eq!(st.account.as_deref(), Some("palfan"));
        // A Steam Guard prompt arrives without a newline.
        let mut pending =
            "STEAM GUARD! Please enter the auth code sent to the email at p***@x.com: ".to_owned();
        st.partial(&mut pending).await;
        assert!(pending.is_empty());
        assert_eq!(hub.prompt().unwrap().code_kind.as_deref(), Some("email"));
        assert!(st.stop.is_none());
    }

    #[tokio::test]
    async fn unattended_jobs_stop_at_a_prompt_and_expired_sessions_are_named() {
        let hub = JobHub::default();
        let (_cancel, _rx) = hub.begin("update", "steam_signin");
        let mut st = OutputState {
            hub: &hub,
            console: None,
            attended: false,
            lines: Vec::new(),
            qr_rows: None,
            qr_announced: false,
            prompt_since: None,
            last_progress: None,
            account: None,
            stop: None,
        };
        st.line("STEAM GUARD! Use the Steam Mobile App to confirm your sign in...")
            .await;
        assert!(st.stop.as_deref().unwrap().contains("unattended"));
        st.stop = None;
        st.attended = true;
        st.line("Enter account password for \"palfan\": ").await;
        assert!(st.stop.as_deref().unwrap().contains("expired"));
    }

    #[test]
    fn login_ids_are_stable_and_distinct() {
        assert_eq!(login_id("eternia-isles"), login_id("eternia-isles"));
        assert_ne!(login_id("eternia-isles"), login_id("furralis-v1"));
    }

    #[test]
    fn sessions_and_reports_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        assert!(session_info(dir.path()).is_none());
        let info = session().unwrap();
        rt.block_on(save_session(dir.path(), &info));
        assert_eq!(session_info(dir.path()), Some(info));
        std::fs::create_dir_all(dir.path().join("home/.local/share")).unwrap();
        rt.block_on(forget_session(dir.path())).unwrap();
        assert!(session_info(dir.path()).is_none());
        assert!(!dir.path().join("home").exists());

        assert!(load_report(dir.path()).is_none());
        let report = UpdateReport {
            at: "2026-12-15T00:00:00Z".into(),
            trigger: "manual".into(),
            error: Some("Steam denied the depot manifest (Access Denied)".into()),
            ..Default::default()
        };
        rt.block_on(save_report(dir.path(), &report));
        assert_eq!(load_report(dir.path()), Some(report));
    }
}
