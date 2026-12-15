//! The supervisor event loop: exclusively owns the single running instance,
//! services control actions (start/stop/kill/restart/update/adopt/settings/
//! shutdown), reacts to container exits, schedules the docker recheck timer
//! after a crash, and quietly re-probes while detached so a container that
//! appears late (restart-policy backoff, manual `docker start`) is adopted
//! instead of leaving the panel reporting a dead instance forever. It also
//! runs the scheduled restart and persists the console lock state.
//!
//! Supervision split: the container's restart policy owns revival; the panel
//! re-attaches and reports. The panel NEVER restarts a container itself
//! after a crash — it only re-attaches when the daemon brings it back.
//!
//! Honest lifecycle: a restart is `Restarting` from the moment it is
//! accepted until the NEW process has answered the readiness probe, and the
//! action stays `running` for exactly as long (see `Snapshot::action`). The
//! REST proxy refuses to relay anything while the instance is not `Running`,
//! so no caller is served the old world's numbers or a half-loaded new one.

use chrono::{DateTime, Duration, Utc};
use omnipal_core::{config::Config, files::atomic_write};
use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};
use tokio::sync::{Mutex, mpsc, watch};
use tokio_util::sync::CancellationToken;

use super::commands::{ActionReceipt, Control};
use super::console::Console;
use super::docker::attach_running_container;
use super::launch::launch;
use super::runtime::{Running, drain, terminate, wait_running};
use super::schedule;
use super::types::{ActionState, LaunchContext, ServerPaths, ServerSettings, Snapshot, Status};
use super::update::{self, Trigger, UpdateControl};
use crate::instances::container_name;
use crate::palworld::container_env::UpdateMode;
use crate::palworld::rest::RestClient;
use crate::palworld::steam_update::{self, UpdateReport};

async fn lock_state(state_dir: &std::path::Path, locked: bool) {
    let data = format!(
        "console:\n  state: {}\n  timestamp: {}\n",
        if locked { "locked" } else { "unlocked" },
        chrono::Utc::now().timestamp()
    );
    if let Err(e) = atomic_write(&state_dir.join("console_lock_state.yaml"), data.as_bytes()).await
    {
        tracing::error!(%e, "console lock persistence failed");
    }
}

/** REST answering is the "ready" signal — but Palworld's REST API listens
 * before the map has finished loading, so ONE answer is no proof that the
 * world is up. The instance is declared `Running` only once the API has
 * KEPT answering for the settle window (`ready_settle_seconds`), or after
 * a generous timeout with a warning. A restart in flight stays `Restarting`
 * until then; its action is closed here, not when the request was accepted. */
fn spawn_readiness_probe(
    state: watch::Sender<Snapshot>,
    rest: RestClient,
    console: Console,
    shutdown: CancellationToken,
    settle: StdDuration,
) {
    tokio::spawn(async move {
        const TICK: StdDuration = StdDuration::from_secs(5);
        const GIVE_UP_AFTER: StdDuration = StdDuration::from_secs(15 * 60);
        let started = Instant::now();
        let mut answering_since: Option<Instant> = None;
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(TICK) => {}
            }
            // A stop/crash while probing owns the state machine; never touch it.
            if !state.borrow().status.is_booting() {
                return;
            }
            if rest.metrics().await.is_ok() {
                let since = *answering_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= settle {
                    let was_restarting = state.borrow().status == Status::Restarting;
                    state.send_modify(|s| {
                        s.status = Status::Running;
                        close_boot_action(s, "and the world is ready");
                    });
                    console
                        .publish(
                            if was_restarting {
                                "[LOCAL] Restart complete — the new server process is up and \
                                 the game REST API has been answering steadily."
                                    .into()
                            } else {
                                "[LOCAL] World ready — the game REST API has been answering \
                                 steadily."
                                    .into()
                            },
                            "panel",
                            false,
                        )
                        .await;
                    return;
                }
            } else {
                // A missed answer restarts the settle window.
                answering_since = None;
            }
            if started.elapsed() > GIVE_UP_AFTER {
                state.send_modify(|s| {
                    s.status = Status::Running;
                    close_boot_action(s, "(REST never settled; marked running anyway)");
                });
                console
                    .publish(
                        "[LOCAL] REST API still not settling after 15 minutes — marking the \
                         server running anyway. It may still be loading, or REST may be broken."
                            .into(),
                        "panel",
                        false,
                    )
                    .await;
                return;
            }
        }
    });
}

/// Complete a start/restart/update action that was waiting on readiness.
fn close_boot_action(snapshot: &mut Snapshot, tail: &str) {
    let Some(action) = snapshot
        .action
        .as_mut()
        .filter(|a| a.is_running() && matches!(a.kind.as_str(), "start" | "restart" | "update"))
    else {
        return;
    };
    let what = match action.kind.as_str() {
        "start" => "Server started".to_owned(),
        "restart" => "Server restarted".to_owned(),
        "update" => match snapshot.update.as_ref().filter(|r| r.ok) {
            Some(r) => format!("{}; server started", r.summary()),
            None => "Server updated".to_owned(),
        },
        other => format!("Server {other} finished"),
    };
    action.finish("done", format!("{what} {tail}"));
}

/** The blank-world guard: PalServer rewrites GameUserSettings.ini at boot,
 * so re-check a minute after the container is up and shout when the world
 * it is actually playing is not the one on disk. */
fn spawn_world_guard(
    paths: omnipal_core::paths::InstancePaths,
    console: Console,
    shutdown: CancellationToken,
) {
    tokio::spawn(async move {
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tokio::time::sleep(StdDuration::from_secs(75)) => {}
        }
        let check = crate::palworld::world::check(&paths.server).await;
        if let Some(line) = crate::palworld::world::warning_line(&check) {
            console.publish(line, "panel", false).await;
        }
    });
}

/// Everything the stop/start helpers borrow from the loop.
struct Ctx<'a> {
    config: &'a Arc<Config>,
    state: &'a watch::Sender<Snapshot>,
    settings: &'a watch::Sender<ServerSettings>,
    launch_tx: &'a watch::Sender<LaunchContext>,
    console: &'a Console,
    shutdown: &'a CancellationToken,
    paths: &'a ServerPaths,
    update_control: &'a UpdateControl,
}

impl Ctx<'_> {
    fn rest(&self) -> RestClient {
        RestClient::new(&container_name(&self.launch_tx.borrow().instance_id))
    }
    async fn publish(&self, line: impl Into<String>) {
        self.console.publish(line.into(), "panel", false).await;
    }
}

/// The graceful ladder (`runtime::terminate`) plus the reader teardown. The
/// status is the caller's to keep: `Stopping` for a user stop, `Restarting`
/// for a restart in flight.
async fn stop_attached(
    cx: &Ctx<'_>,
    running: &mut Option<Running>,
    force: bool,
) -> anyhow::Result<()> {
    let Some(mut r) = running.take() else {
        return Ok(());
    };
    let options = cx.settings.borrow().clone();
    let rest = cx.rest();
    let result = terminate(&mut r, &options, &rest, force).await;
    drain(r).await;
    if let Err(e) = &result {
        tracing::warn!(%e, "stop required container cleanup");
    }
    result
}

/// Launch a fresh container and attach the readiness probe. `restarting`
/// keeps the status on `Restarting` — a restart is not finished until the
/// world is ready — and holds the blank-world guard (the world was just
/// checked on the way down). Otherwise the instance is `Starting`.
///
/// `plan` (from [`update::plan`]) runs the SteamCMD job first, with the
/// instance `Updating`. A failed update still launches the installed build
/// — a stale server beats a dead one — except when there is nothing
/// installed, or a stop cancelled the job. The report is returned so the
/// caller can close its action honestly.
async fn start_attached(
    cx: &Ctx<'_>,
    running: &mut Option<Running>,
    plan: Option<Trigger>,
    restarting: bool,
) -> anyhow::Result<Option<UpdateReport>> {
    if running.is_some() {
        anyhow::bail!("Server is already running");
    }
    let current = cx.settings.borrow().clone();
    let ctx = cx.launch_tx.borrow().clone();
    let settle = StdDuration::from_secs(current.ready_settle_seconds);
    // Blank-world guard, pre-boot: shout before the container even starts
    // when the configured GUID has no real save behind it.
    if let Some(line) = crate::palworld::world::warning_line(
        &crate::palworld::world::check(&ctx.paths.server).await,
    ) {
        cx.console.publish(line, "panel", false).await;
    }
    let mut report = None;
    if let Some(trigger) = plan {
        cx.state.send_modify(|s| s.status = Status::Updating);
        let r = update::refresh(
            cx.config,
            &ctx,
            cx.console,
            cx.update_control,
            cx.shutdown,
            trigger,
        )
        .await;
        update::save_report(&cx.paths.state_dir, &r).await;
        cx.state.send_modify(|s| s.update = Some(r.clone()));
        let cancelled = r.error.as_deref() == Some(steam_update::CANCELLED);
        if cancelled || (trigger == Trigger::Install && !r.ok) {
            cx.state.send_modify(|s| {
                s.status = Status::Stopped;
                s.pid = None;
            });
            if cancelled {
                anyhow::bail!("the game update was cancelled; the server stays stopped");
            }
            anyhow::bail!(
                "the game server could not be installed: {}{}",
                r.error.as_deref().unwrap_or("unknown error"),
                r.hint
                    .as_deref()
                    .map(|h| format!(" — {h}"))
                    .unwrap_or_default()
            );
        }
        if !r.ok {
            cx.publish(
                "[LOCAL] Starting the installed build instead; players on the newer client \
                 cannot join until the update succeeds.",
            )
            .await;
        }
        report = Some(r);
    }
    match launch(cx.config, &current, &ctx, cx.console, UpdateMode::Keep).await {
        Ok(r) => {
            let pid = r.pid;
            let started = r.started;
            cx.state.send_modify(|s| {
                s.status = if restarting {
                    Status::Restarting
                } else {
                    Status::Starting
                };
                s.pid = Some(pid);
                s.started_at = Some(started);
            });
            *running = Some(r);
            lock_state(&cx.paths.state_dir, true).await;
            spawn_readiness_probe(
                cx.state.clone(),
                cx.rest(),
                cx.console.clone(),
                cx.shutdown.clone(),
                settle,
            );
            if !restarting {
                spawn_world_guard(ctx.paths.clone(), cx.console.clone(), cx.shutdown.clone());
            }
            Ok(report)
        }
        Err(e) => {
            cx.state.send_modify(|s| {
                s.status = Status::Stopped;
                s.pid = None;
            });
            cx.console
                .publish(format!("[LOCAL] Start failed: {e:#}"), "panel", false)
                .await;
            Err(e)
        }
    }
}

/// Players online right now, or `None` when the game REST API does not
/// answer within a few seconds (the server is down or still loading).
async fn count_players_online(cx: &Ctx<'_>) -> Option<u32> {
    tokio::time::timeout(StdDuration::from_secs(3), cx.rest().players())
        .await
        .ok()?
        .ok()
        .map(|players| players.iter().filter(|p| !p.is_loading()).count() as u32)
}

/// The scheduled restart's timers.
#[derive(Default)]
struct RestartTimers {
    /// The next slot; `None` while the schedule is off.
    next: Option<DateTime<Utc>>,
    /// Warning instants leading up to `next`, soonest last.
    warnings: Vec<DateTime<Utc>>,
}

impl RestartTimers {
    /// Re-anchor on the settings; warnings already in the past are dropped
    /// (a "10 minutes" broadcast three minutes before would be a lie).
    fn reschedule(&mut self, settings: &super::types::RestartSchedule, now: DateTime<Utc>) {
        self.next = settings
            .enabled
            .then(|| schedule::next_run(settings, now))
            .flatten();
        self.warnings = self
            .next
            .map(|next| {
                schedule::warning_offsets(settings)
                    .into_iter()
                    .map(|minutes| next - Duration::minutes(minutes))
                    .filter(|at| *at > now)
                    .collect()
            })
            .unwrap_or_default();
    }
    /// Soonest pending instant, for the loop's timer.
    fn due(&self) -> Option<DateTime<Utc>> {
        self.warnings
            .last()
            .copied()
            .into_iter()
            .chain(self.next)
            .min()
    }
}

fn publish_restart(cx: &Ctx<'_>, next: Option<DateTime<Utc>>, deferred: bool) {
    cx.state.send_modify(|s| {
        s.restart.next_run = next.map(|t| t.to_rfc3339());
        s.restart.deferred = deferred;
    });
}

/// Broadcast a restart warning — only while someone is online.
async fn announce_warning(cx: &Ctx<'_>, text: &str) {
    let rest = cx.rest();
    let online = tokio::time::timeout(StdDuration::from_secs(3), rest.players()).await;
    match online {
        Ok(Ok(players)) if players.is_empty() => return,
        Err(_) | Ok(Err(_)) => return,
        Ok(Ok(_)) => {}
    }
    if let Err(e) = rest.announce(text).await {
        tracing::debug!(%e, "restart warning announce failed");
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn supervise(
    config: Arc<Config>,
    shutdown: CancellationToken,
    paths: ServerPaths,
    operations: Arc<Mutex<()>>,
    update_control: Arc<UpdateControl>,
    mut controls: mpsc::Receiver<Control>,
    state: watch::Sender<Snapshot>,
    settings: watch::Sender<ServerSettings>,
    launch_tx: watch::Sender<LaunchContext>,
    console: Console,
) {
    let mut running: Option<Running> = None;
    // Next automatic RECHECK: attach only when the daemon revived the
    // container; never create or start anything.
    let mut recheck_at: Option<tokio::time::Instant> = None;
    // Quiet idle probe while nothing is attached: the daemon's restart
    // policy revives with exponential backoff (often long after the single
    // post-crash recheck) and a manual `docker start` lands whenever it
    // lands. Without this the panel would report a running game as stopped
    // forever — the "non-running servers never refresh" bug.
    const IDLE_RECHECK: StdDuration = StdDuration::from_secs(15);
    let mut idle_recheck_at = tokio::time::Instant::now() + IDLE_RECHECK;
    // Automatic update checks (UpdatePolicy::auto): when the next one is
    // due, consecutive failed runs (each doubles the wait, capped), and the
    // build already announced as waiting for an empty server.
    let mut update_check_at = tokio::time::Instant::now() + StdDuration::from_secs(120);
    let mut auto_failures: u32 = 0;
    let mut announced_build: Option<String> = None;
    let cx = Ctx {
        config: &config,
        state: &state,
        settings: &settings,
        launch_tx: &launch_tx,
        console: &console,
        shutdown: &shutdown,
        paths: &paths,
        update_control: &update_control,
    };
    let mut restart = RestartTimers::default();
    restart.reschedule(&settings.borrow().restart_schedule, Utc::now());
    publish_restart(&cx, restart.next, false);
    lock_state(&paths.state_dir, false).await;
    loop {
        enum Wake {
            Control(Option<Control>),
            /// Human-readable description of how the container ended.
            Exit(String),
            Recheck,
            /// Periodic detached probe (see IDLE_RECHECK).
            Idle,
            /// Scheduled-restart warning or slot.
            Timer,
            /// Automatic game-update check.
            UpdateCheck,
            Shutdown,
        }
        // Recomputed each iteration so the select sees a fresh Copy deadline
        // and the async block captures nothing long-lived.
        let idle_deadline = if running.is_none() {
            Some(idle_recheck_at)
        } else {
            None
        };
        let timer_deadline = restart.due().and_then(|at| {
            tokio::time::Instant::now().checked_add((at - Utc::now()).to_std().unwrap_or_default())
        });
        let update_deadline = settings.borrow().updates.auto.then_some(update_check_at);
        let wake = tokio::select! {
            biased;
            _ = shutdown.cancelled() => Wake::Shutdown,
            c = controls.recv() => Wake::Control(c),
            exit = async { match running.as_mut() { Some(r) => wait_running(r).await, None => std::future::pending().await } } => Wake::Exit(exit),
            _ = async { match recheck_at { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::Recheck,
            _ = async { match idle_deadline { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::Idle,
            _ = async { match timer_deadline { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::Timer,
            _ = async { match update_deadline { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::UpdateCheck,
        };
        match wake {
            Wake::Shutdown | Wake::Control(None) => {
                // A container outlives the panel on purpose: detach and
                // leave it to its restart policy.
                if let Some(r) = running.take() {
                    state.send_modify(|s| s.status = Status::Stopping);
                    tracing::info!(
                        "detaching container at panel shutdown; restart policy keeps it running"
                    );
                    drain(r).await;
                }
                lock_state(&paths.state_dir, false).await;
                break;
            }
            Wake::Control(Some(Control::Shutdown(reply))) => {
                state.send_modify(|s| s.status = Status::Stopping);
                if let Some(r) = running.take() {
                    tracing::info!("detaching container; restart policy keeps it running");
                    drain(r).await;
                }
                lock_state(&paths.state_dir, false).await;
                state.send_modify(|s| {
                    s.status = Status::Stopped;
                    s.pid = None;
                    s.started_at = None;
                });
                let _ = reply.send(Ok("Server stopped".into()));
                break;
            }
            Wake::Control(Some(Control::Adopt(reply))) => {
                // After a panel restart, adopt a container that is still
                // active instead of reporting the instance stopped.
                let ctx = launch_tx.borrow().clone();
                let settle = StdDuration::from_secs(settings.borrow().ready_settle_seconds);
                let result = if running.is_some() {
                    Ok("Server is already running".into())
                } else {
                    state.send_modify(|s| s.status = Status::Starting);
                    match attach_running_container(&config, &console, &ctx).await {
                        Ok(r) => {
                            let pid = r.pid;
                            let started = r.started;
                            state.send_modify(|s| {
                                s.status = Status::Starting;
                                s.pid = Some(pid);
                                s.started_at = Some(started);
                                s.crash_count = 0;
                            });
                            running = Some(r);
                            lock_state(&paths.state_dir, true).await;
                            spawn_readiness_probe(
                                state.clone(),
                                cx.rest(),
                                console.clone(),
                                shutdown.clone(),
                                settle,
                            );
                            Ok(format!(
                                "Adopted running container {}",
                                container_name(&ctx.instance_id)
                            ))
                        }
                        Err(_) => {
                            state.send_modify(|s| s.status = Status::Stopped);
                            Ok("nothing to adopt".into())
                        }
                    }
                };
                let _ = reply.send(result);
            }
            Wake::Control(Some(Control::Settings(new, reply))) => {
                let result = async {
                    atomic_write(
                        &paths.settings_path,
                        serde_yaml::to_string(&new)?.as_bytes(),
                    )
                    .await?;
                    Ok::<_, anyhow::Error>("Server settings updated".into())
                }
                .await;
                if result.is_ok() {
                    let was_auto = settings.borrow().auto_restart;
                    if !new.auto_restart {
                        recheck_at = None;
                        state.send_modify(|s| s.crash_count = 0);
                    }
                    state.send_modify(|s| s.auto_restart = new.auto_restart);
                    // A live toggle reaches the daemon immediately so the
                    // policy matches what the UI shows; the next start
                    // recreates the container with the same setting anyway.
                    if new.auto_restart != was_auto && running.is_some() {
                        let container = container_name(&launch_tx.borrow().instance_id);
                        let policy = if new.auto_restart {
                            "unless-stopped"
                        } else {
                            "no"
                        };
                        if let Err(e) = crate::docker::set_restart_policy(&container, policy).await
                        {
                            tracing::warn!(%e, "live restart-policy update failed");
                        }
                    }
                    // The restart schedule follows the saved settings at once.
                    restart.reschedule(&new.restart_schedule, Utc::now());
                    publish_restart(&cx, restart.next, false);
                    settings.send_replace(new);
                }
                let _ = reply.send(result);
            }
            Wake::Control(Some(Control::Action(action, receipt))) => {
                let mut reply = Some(receipt);
                if !["start", "stop", "kill", "restart", "update"].contains(&action.as_str()) {
                    let _ = reply
                        .take()
                        .unwrap()
                        .send(Err(anyhow::anyhow!("Unknown action: {action}")));
                    continue;
                }
                recheck_at = None;
                let restarting = matches!(action.as_str(), "restart" | "update");
                // Whether the launch updates the game files first: always
                // for the update action, otherwise per the update policy
                // (and always when nothing is installed).
                // (A start on a running server launches nothing: no plan.)
                let plan = if matches!(action.as_str(), "start" | "restart" | "update")
                    && !(action == "start" && running.is_some())
                {
                    let ctx = launch_tx.borrow().clone();
                    let current = settings.borrow().clone();
                    let forced = (action == "update").then_some(Trigger::Manual);
                    update::plan(&ctx, &current, forced, &console).await
                } else {
                    None
                };
                // Who this is about to disconnect — reported with the action
                // so people and scripts can ask first.
                let online = count_players_online(&cx).await;
                let mut tracked = ActionState::new(&action);
                let accepted = match action.as_str() {
                    "stop" | "kill" => "stopping",
                    "restart" | "update" => "restarting",
                    _ => "starting",
                }
                .to_owned();
                // Stop, restart, and update all run the graceful ladder and
                // can easily outlast an HTTP timeout: reply immediately and
                // surface the outcome through the console and the status.
                // Only they consume the sender (start's and kill's reply
                // must survive to the end of this arm).
                // A start that updates first (a first install above all)
                // runs SteamCMD for minutes: it replies early too.
                let early = matches!(action.as_str(), "stop" | "restart" | "update")
                    || (action == "start" && plan.is_some());
                if early && let Some(r) = reply.take() {
                    let message = match action.as_str() {
                        "restart" => "Restart in progress",
                        "update" => "Update in progress",
                        "start" if plan == Some(Trigger::Install) => {
                            "Installing the game server with SteamCMD before it starts"
                        }
                        "start" => "Updating the game build before the server starts",
                        _ => "Stop started — graceful shutdown in progress",
                    };
                    let _ = r.send(Ok(ActionReceipt {
                        message: message.into(),
                        id: Some(tracked.id.clone()),
                        state: accepted.clone(),
                        players_online: online,
                    }));
                }
                let mut result: anyhow::Result<String> = Ok(String::new());
                if action != "start" {
                    state.send_modify(|s| {
                        s.status = if restarting {
                            Status::Restarting
                        } else {
                            Status::Stopping
                        };
                        s.action = Some(tracked.clone());
                    });
                    let stopped = stop_attached(&cx, &mut running, action == "kill").await;
                    state.send_modify(|s| {
                        if !restarting {
                            s.status = Status::Stopped;
                        }
                        s.pid = None;
                        s.started_at = None;
                        s.crash_count = 0;
                    });
                    lock_state(&paths.state_dir, false).await;
                    if !restarting {
                        match stopped {
                            Ok(()) => {
                                let done = if action == "kill" {
                                    "Server killed"
                                } else {
                                    "Server stopped"
                                };
                                tracked.finish("done", done);
                                result = Ok(done.into());
                            }
                            Err(e) => {
                                tracked.finish("failed", format!("Server did not stop: {e:#}"));
                                result = Err(e);
                            }
                        }
                    }
                }
                if matches!(action.as_str(), "start" | "restart" | "update") {
                    if running.is_some() {
                        tracked.finish("done", "Server is already running");
                        result = Ok("Server is already running".into());
                    } else {
                        state.send_modify(|s| {
                            s.action = Some(tracked.clone());
                            s.crash_count = 0;
                        });
                        console.reset_stats();
                        let launched = start_attached(&cx, &mut running, plan, restarting).await;
                        match launched {
                            // An update that failed launched the installed
                            // build: the server is up, the update is not.
                            Ok(Some(report)) if action == "update" && !report.ok => {
                                let message = format!(
                                    "{}. Started the installed build {} instead.",
                                    report.summary(),
                                    report.from_build.as_deref().unwrap_or("?")
                                );
                                tracked.finish("failed", message.clone());
                                result = Err(anyhow::anyhow!(message));
                            }
                            // The action is closed by the readiness probe,
                            // once the new process has answered steadily.
                            Ok(_) => result = Ok("Container started".into()),
                            Err(e) => {
                                tracked.finish("failed", format!("Start failed: {e:#}"));
                                result = Err(e);
                            }
                        }
                    }
                }
                let final_state = tracked.state.clone();
                state.send_modify(|s| s.action = Some(tracked.clone()));
                if let Some(r) = reply {
                    let _ = r.send(result.map(|message| ActionReceipt {
                        message,
                        id: Some(tracked.id),
                        state: final_state,
                        players_online: online,
                    }));
                }
            }
            Wake::Exit(exit) => {
                if let Some(r) = running.take() {
                    drain(r).await;
                }
                if exit == "reattach needed" {
                    // The container is still running; only the panel's attach
                    // plumbing died. Re-attach without a crash.
                    console
                        .publish(
                            "[LOCAL] Container still running; reattaching console.".into(),
                            "panel",
                            false,
                        )
                        .await;
                    state.send_modify(|s| s.status = Status::Starting);
                    let ctx = launch_tx.borrow().clone();
                    let settle = StdDuration::from_secs(settings.borrow().ready_settle_seconds);
                    match attach_running_container(&config, &console, &ctx).await {
                        Ok(r) => {
                            let pid = r.pid;
                            let started = r.started;
                            state.send_modify(|s| {
                                s.status = Status::Starting;
                                s.pid = Some(pid);
                                s.started_at = Some(started);
                            });
                            running = Some(r);
                            lock_state(&paths.state_dir, true).await;
                            spawn_readiness_probe(
                                state.clone(),
                                cx.rest(),
                                console.clone(),
                                shutdown.clone(),
                                settle,
                            );
                        }
                        Err(e) => {
                            state.send_modify(|s| s.status = Status::Crashed);
                            console
                                .publish(format!("[LOCAL] Reattach failed: {e:#}"), "panel", false)
                                .await;
                            let delay = settings.borrow().auto_restart_delay.max(1);
                            recheck_at =
                                Some(tokio::time::Instant::now() + StdDuration::from_secs(delay));
                        }
                    }
                    continue;
                }
                let clean = exit.ends_with("(exit code 0)");
                let how = exit.clone();
                state.send_modify(|s| {
                    s.status = if clean {
                        Status::Stopped
                    } else {
                        Status::Crashed
                    };
                    s.pid = None;
                    s.started_at = None;
                    if !clean {
                        s.crash_count += 1;
                    }
                    // A start or restart that was still waiting for the
                    // world never completed: say so instead of leaving a
                    // `running` action behind forever.
                    if let Some(action) = s.action.as_mut().filter(|a| {
                        a.is_running() && matches!(a.kind.as_str(), "start" | "restart" | "update")
                    }) {
                        action.finish(
                            "failed",
                            format!("The container exited during the {} ({how})", action.kind),
                        );
                    }
                });
                lock_state(&paths.state_dir, false).await;
                let crashes = state.borrow().crash_count;
                if clean {
                    console
                        .publish(
                            format!(
                                "[LOCAL] {exit}; the container stays down unless its restart \
                                 policy revives it."
                            ),
                            "panel",
                            false,
                        )
                        .await;
                } else {
                    console
                        .publish(
                            format!(
                                "[LOCAL] {exit}, crash #{crashes}; the restart policy owns \
                                 revival and the panel reattaches once it runs again."
                            ),
                            "panel",
                            false,
                        )
                        .await;
                }
                // Recheck soon: attach when the daemon brought the container
                // back, stay hands-off when it did not.
                let delay = settings.borrow().auto_restart_delay.max(1);
                recheck_at = Some(tokio::time::Instant::now() + StdDuration::from_secs(delay));
            }
            Wake::Recheck => {
                recheck_at = None;
                // An idle probe may have attached first; never double-attach
                // (each attach spawns its own logs reader + docker monitor).
                if running.is_some() {
                    continue;
                }
                state.send_modify(|s| s.status = Status::Starting);
                console.reset_stats();
                let ctx = launch_tx.borrow().clone();
                let settle = StdDuration::from_secs(settings.borrow().ready_settle_seconds);
                // Docker recheck: attach when the restart policy revived the
                // container, never start or create anything.
                match attach_running_container(&config, &console, &ctx).await {
                    Ok(r) => {
                        let pid = r.pid;
                        let started = r.started;
                        // crash_count is deliberately NOT reset here: the
                        // restart budget counts across revivals.
                        state.send_modify(|s| {
                            s.status = Status::Starting;
                            s.pid = Some(pid);
                            s.started_at = Some(started);
                        });
                        running = Some(r);
                        lock_state(&paths.state_dir, true).await;
                        spawn_readiness_probe(
                            state.clone(),
                            cx.rest(),
                            console.clone(),
                            shutdown.clone(),
                            settle,
                        );
                    }
                    Err(e) => {
                        // The container is genuinely not running (the policy
                        // did not revive it): report stopped unless this was
                        // a real crash.
                        state.send_modify(|s| {
                            s.status = if s.crash_count == 0 {
                                Status::Stopped
                            } else {
                                Status::Crashed
                            };
                        });
                        tracing::debug!(%e, "container not revived by restart policy");
                    }
                }
            }
            Wake::Idle => {
                idle_recheck_at = tokio::time::Instant::now() + IDLE_RECHECK;
                // Quiet probe: attach only when the container is genuinely
                // up; touch no state when it is not, so a deliberately
                // stopped instance never flaps. Never starts anything.
                if running.is_some() {
                    continue;
                }
                let ctx = launch_tx.borrow().clone();
                let settle = StdDuration::from_secs(settings.borrow().ready_settle_seconds);
                match attach_running_container(&config, &console, &ctx).await {
                    Ok(r) => {
                        let pid = r.pid;
                        let started = r.started;
                        console
                            .publish(
                                "[LOCAL] Container appeared; reattaching console and monitoring."
                                    .into(),
                                "panel",
                                false,
                            )
                            .await;
                        state.send_modify(|s| {
                            s.status = Status::Starting;
                            s.pid = Some(pid);
                            s.started_at = Some(started);
                        });
                        running = Some(r);
                        // The pending crash recheck is now moot: this probe
                        // attached first, and a second attach would duplicate
                        // the console plumbing.
                        recheck_at = None;
                        lock_state(&paths.state_dir, true).await;
                        spawn_readiness_probe(
                            state.clone(),
                            cx.rest(),
                            console.clone(),
                            shutdown.clone(),
                            settle,
                        );
                    }
                    Err(_) => { /* genuinely down; stay stopped */ }
                }
            }
            Wake::Timer => {
                let now = Utc::now();
                let schedule_now = settings.borrow().restart_schedule.clone();
                while let Some(at) = restart.warnings.last().copied()
                    && at <= now
                {
                    restart.warnings.pop();
                    let minutes = restart
                        .next
                        .map(|next| (next - at).num_minutes().max(1))
                        .unwrap_or(1);
                    announce_warning(&cx, &schedule::warning_text(&schedule_now, minutes)).await;
                }
                if !restart.next.is_some_and(|next| next <= now) {
                    continue;
                }
                // The slot arrived. Only a server whose world is up is
                // restarted; a stopped one is left alone and the next slot
                // is scheduled as usual (a boot or a restart already in
                // flight counts as not running).
                let settled = running.is_some() && state.borrow().status == Status::Running;
                let outcome = if !settled {
                    cx.publish(
                        "[LOCAL] Scheduled restart skipped: the server is not running.".to_owned(),
                    )
                    .await;
                    "skipped: the server is not running".to_owned()
                } else if let Ok(_operation) = operations.try_lock() {
                    recheck_at = None;
                    let mut action = ActionState::new("restart");
                    let id = action.id.clone();
                    state.send_modify(|s| {
                        s.status = Status::Restarting;
                        s.action = Some(action.clone());
                        s.crash_count = 0;
                    });
                    console
                        .publish(
                            format!(
                                "[LOCAL] Scheduled restart (action {id}): saving, then \
                                 restarting the server."
                            ),
                            "panel",
                            false,
                        )
                        .await;
                    console.reset_stats();
                    let plan = {
                        let ctx = launch_tx.borrow().clone();
                        let current = settings.borrow().clone();
                        update::plan(&ctx, &current, None, &console).await
                    };
                    let _ = stop_attached(&cx, &mut running, false).await;
                    state.send_modify(|s| {
                        s.pid = None;
                        s.started_at = None;
                        s.crash_count = 0;
                    });
                    lock_state(&paths.state_dir, false).await;
                    match start_attached(&cx, &mut running, plan, true).await {
                        Ok(_) => "restarted".to_owned(),
                        Err(e) => {
                            action.finish("failed", format!("Scheduled restart failed: {e:#}"));
                            state.send_modify(|s| s.action = Some(action.clone()));
                            format!("failed: {e:#}")
                        }
                    }
                } else {
                    // A backup or restore holds the instance: try again
                    // shortly rather than cutting it in half.
                    restart.next = Some(now + Duration::minutes(1));
                    publish_restart(&cx, restart.next, true);
                    console
                        .publish_note(
                            "[LOCAL] Scheduled restart deferred: another operation is running \
                             on this instance."
                                .into(),
                        )
                        .await;
                    continue;
                };
                restart.reschedule(&schedule_now, Utc::now());
                state.send_modify(|s| {
                    s.restart.last_run = Some(now.to_rfc3339());
                    s.restart.last_result = Some(outcome);
                });
                publish_restart(&cx, restart.next, false);
            }
            Wake::UpdateCheck => {
                let every = StdDuration::from_secs(settings.borrow().updates.check_minutes * 60);
                update_check_at = tokio::time::Instant::now() + auto_backoff(every, auto_failures);
                // Only a settled, running server is updated automatically; a
                // stopped one is brought current by its next start.
                if running.is_none() || state.borrow().status != Status::Running {
                    continue;
                }
                let installed = crate::palworld::version::installed(&launch_tx.borrow().paths.game);
                let latest = match crate::palworld::version::latest_cached(StdDuration::from_secs(
                    300,
                ))
                .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::debug!(%e, "automatic update check failed");
                        continue;
                    }
                };
                if crate::palworld::version::is_stale(&installed, &latest) != Some(true) {
                    announced_build = None;
                    auto_failures = 0;
                    continue;
                }
                let latest_build = latest["build_id"].as_str().unwrap_or("?").to_owned();
                if count_players_online(&cx).await != Some(0) {
                    if announced_build.as_deref() != Some(latest_build.as_str()) {
                        announced_build = Some(latest_build.clone());
                        cx.publish(format!(
                            "[LOCAL] Game build {latest_build} is out (installed: {}); the \
                             server updates automatically once nobody is online.",
                            installed.build_id.as_deref().unwrap_or("?")
                        ))
                        .await;
                    }
                    // Look again soon: once patched clients can no longer
                    // join, the server empties on its own.
                    update_check_at =
                        tokio::time::Instant::now() + every.min(StdDuration::from_secs(300));
                    continue;
                }
                let Ok(_operation) = operations.try_lock() else {
                    // A backup or restore holds the instance.
                    update_check_at = tokio::time::Instant::now() + StdDuration::from_secs(60);
                    continue;
                };
                recheck_at = None;
                let mut action = ActionState::new("update");
                let id = action.id.clone();
                state.send_modify(|s| {
                    s.status = Status::Restarting;
                    s.action = Some(action.clone());
                    s.crash_count = 0;
                });
                cx.publish(format!(
                    "[LOCAL] Automatic update (action {id}): build {latest_build} is out and \
                     nobody is online; saving, stopping, and updating."
                ))
                .await;
                console.reset_stats();
                let _ = stop_attached(&cx, &mut running, false).await;
                state.send_modify(|s| {
                    s.pid = None;
                    s.started_at = None;
                    s.crash_count = 0;
                });
                lock_state(&paths.state_dir, false).await;
                let failed =
                    match start_attached(&cx, &mut running, Some(Trigger::Auto), true).await {
                        Ok(Some(report)) if !report.ok => Some(format!(
                            "{}. Started the installed build instead.",
                            report.summary()
                        )),
                        Ok(_) => None,
                        Err(e) => Some(format!("Automatic update failed: {e:#}")),
                    };
                if let Some(message) = failed {
                    auto_failures = auto_failures.saturating_add(1);
                    action.finish("failed", message);
                    state.send_modify(|s| s.action = Some(action.clone()));
                    update_check_at =
                        tokio::time::Instant::now() + auto_backoff(every, auto_failures);
                } else {
                    auto_failures = 0;
                    announced_build = None;
                }
            }
        }
    }
}

/// Wait before the next automatic update check: the configured interval,
/// doubled per consecutive failed run (a fresh patch can stay out of an
/// anonymous session's reach for hours), at most six hours.
fn auto_backoff(every: StdDuration, failures: u32) -> StdDuration {
    every
        .saturating_mul(1u32 << failures.min(5))
        .min(StdDuration::from_secs(6 * 3600))
        .max(every)
}
