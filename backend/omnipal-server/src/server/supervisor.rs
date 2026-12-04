//! The supervisor event loop: exclusively owns the single running instance,
//! services control actions (start/stop/kill/restart/update/adopt/settings/
//! shutdown), reacts to container exits, schedules the docker recheck timer
//! after a crash, and quietly re-probes while detached so a container that
//! appears late (restart-policy backoff, manual `docker start`) is adopted
//! instead of leaving the panel reporting a dead instance forever. Also
//! persists the console lock state.
//!
//! Supervision split: the container's restart policy owns revival; the panel
//! re-attaches and reports. The panel NEVER restarts a container itself
//! after a crash — it only re-attaches when the daemon brings it back.

use omnipal_core::{config::Config, files::atomic_write};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use super::commands::Control;
use super::console::Console;
use super::docker::attach_running_container;
use super::launch::launch;
use super::runtime::{Running, drain, terminate, wait_running};
use super::types::{LaunchContext, ServerPaths, ServerSettings, Snapshot, Status};
use crate::instances::container_name;
use crate::palworld::container_env::UpdateMode;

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

/** REST answering is the real "ready" signal: hold Starting while the
 * container downloads/boots/loads the world and flip to Running the moment
 * the game REST API answers (or after a generous timeout, with a warning). */
fn spawn_readiness_probe(
    state: watch::Sender<Snapshot>,
    rest: crate::palworld::rest::RestClient,
    console: Console,
    shutdown: CancellationToken,
) {
    tokio::spawn(async move {
        const TICK: Duration = Duration::from_secs(5);
        const GIVE_UP_AFTER: Duration = Duration::from_secs(15 * 60);
        let started = Instant::now();
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => return,
                _ = tokio::time::sleep(TICK) => {}
            }
            // A stop/crash while probing owns the state machine; never touch it.
            if state.borrow().status != Status::Starting {
                return;
            }
            if rest.metrics().await.is_ok() {
                state.send_modify(|s| s.status = Status::Running);
                console
                    .publish(
                        "[LOCAL] World ready — the game REST API is answering.".into(),
                        "panel",
                        false,
                    )
                    .await;
                return;
            }
            if started.elapsed() > GIVE_UP_AFTER {
                state.send_modify(|s| s.status = Status::Running);
                console
                    .publish(
                        "[LOCAL] REST API still not answering after 15 minutes — marking the server running anyway. It may still be loading, or REST may be broken.".into(),
                        "panel",
                        false,
                    )
                    .await;
                return;
            }
        }
    });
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
            _ = tokio::time::sleep(Duration::from_secs(75)) => {}
        }
        let check = crate::palworld::world::check(&paths.server).await;
        if let Some(line) = crate::palworld::world::warning_line(&check) {
            console.publish(line, "panel", false).await;
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn supervise(
    config: Arc<Config>,
    paths: ServerPaths,
    mut controls: mpsc::Receiver<Control>,
    state: watch::Sender<Snapshot>,
    settings: watch::Sender<ServerSettings>,
    launch_tx: watch::Sender<LaunchContext>,
    console: Console,
    shutdown: CancellationToken,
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
    const IDLE_RECHECK: Duration = Duration::from_secs(15);
    let mut idle_recheck_at = tokio::time::Instant::now() + IDLE_RECHECK;
    // One-shot update request consumed by the next launch.
    let mut pending_update: UpdateMode = UpdateMode::Keep;
    lock_state(&paths.state_dir, false).await;
    loop {
        enum Wake {
            Control(Option<Control>),
            /// Human-readable description of how the container ended.
            Exit(String),
            Recheck,
            /// Periodic detached probe (see IDLE_RECHECK).
            Idle,
            Shutdown,
        }
        // Recomputed each iteration so the select sees a fresh Copy deadline
        // and the async block captures nothing long-lived.
        let idle_deadline = if running.is_none() {
            Some(idle_recheck_at)
        } else {
            None
        };
        let wake = tokio::select! {
            biased;
            _ = shutdown.cancelled() => Wake::Shutdown,
            c = controls.recv() => Wake::Control(c),
            exit = async { match running.as_mut() { Some(r) => wait_running(r).await, None => std::future::pending().await } } => Wake::Exit(exit),
            _ = async { match recheck_at { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::Recheck,
            _ = async { match idle_deadline { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::Idle,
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
                let result = if running.is_some() {
                    Ok("Server is already running".into())
                } else {
                    state.send_modify(|s| s.status = Status::Starting);
                    match attach_running_container(&config, &console, &ctx).await {
                        Ok(r) => {
                            let pid = r.pid;
                            state.send_modify(|s| {
                                s.status = Status::Starting;
                                s.pid = Some(pid);
                                s.started_at = Some(Instant::now());
                                s.crash_count = 0;
                            });
                            running = Some(r);
                            lock_state(&paths.state_dir, true).await;
                            spawn_readiness_probe(
                                state.clone(),
                                crate::palworld::rest::RestClient::new(&container_name(
                                    &ctx.instance_id,
                                )),
                                console.clone(),
                                shutdown.clone(),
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
                    settings.send_replace(new);
                }
                let _ = reply.send(result);
            }
            Wake::Control(Some(Control::Action(action, reply))) => {
                if !["start", "stop", "kill", "restart", "update"].contains(&action.as_str()) {
                    let _ = reply.send(Err(anyhow::anyhow!("Unknown action: {action}")));
                    continue;
                }
                recheck_at = None;
                if action == "update" {
                    pending_update = UpdateMode::Update;
                }
                // Stop, restart, and update all run the graceful ladder and
                // can easily outlast an HTTP timeout: reply immediately and
                // surface the outcome through the console and the status.
                // Only the long-running actions reply early — and only they
                // consume the sender (start's reply must survive to the end
                // of this arm, or the API reports a dead supervisor).
                let mut reply = Some(reply);
                if matches!(action.as_str(), "stop" | "restart" | "update")
                    && let Some(r) = reply.take()
                {
                    let msg = match action.as_str() {
                        "restart" => "Restart in progress",
                        "update" => "Update in progress",
                        _ => "Stop started — graceful shutdown in progress",
                    };
                    let _ = r.send(Ok(msg.into()));
                }
                if action != "start" {
                    state.send_modify(|s| s.status = Status::Stopping);
                    if let Some(mut r) = running.take() {
                        let options = settings.borrow().clone();
                        let ctx = launch_tx.borrow().clone();
                        let rest = crate::palworld::rest::RestClient::new(&container_name(
                            &ctx.instance_id,
                        ));
                        let result = terminate(&mut r, &options, &rest, action == "kill").await;
                        drain(r).await;
                        if let Err(e) = result {
                            tracing::warn!(%e, "stop required container cleanup");
                        }
                    }
                    state.send_modify(|s| {
                        s.status = Status::Stopped;
                        s.pid = None;
                        s.started_at = None;
                        s.crash_count = 0;
                    });
                    lock_state(&paths.state_dir, false).await;
                }
                let result = if action == "start" || action == "restart" || action == "update" {
                    if running.is_some() {
                        Ok("Server is already running".into())
                    } else {
                        state.send_modify(|s| {
                            s.status = Status::Starting;
                            s.crash_count = 0;
                        });
                        console.reset_stats();
                        let current = settings.borrow().clone();
                        let ctx = launch_tx.borrow().clone();
                        // Blank-world guard, pre-boot: shout before the
                        // container even starts when the configured GUID has
                        // no real save behind it.
                        if let Some(line) = crate::palworld::world::warning_line(
                            &crate::palworld::world::check(&ctx.paths.server).await,
                        ) {
                            console.publish(line, "panel", false).await;
                        }
                        let update = std::mem::replace(&mut pending_update, UpdateMode::Keep);
                        match launch(&config, &current, &ctx, &console, update).await {
                            Ok(r) => {
                                let pid = r.pid;
                                state.send_modify(|s| {
                                    s.status = Status::Starting;
                                    s.pid = Some(pid);
                                    s.started_at = Some(Instant::now());
                                });
                                running = Some(r);
                                lock_state(&paths.state_dir, true).await;
                                spawn_readiness_probe(
                                    state.clone(),
                                    crate::palworld::rest::RestClient::new(&container_name(
                                        &ctx.instance_id,
                                    )),
                                    console.clone(),
                                    shutdown.clone(),
                                );
                                spawn_world_guard(
                                    ctx.paths.clone(),
                                    console.clone(),
                                    shutdown.clone(),
                                );
                                Ok("Container started".into())
                            }
                            Err(e) => {
                                state.send_modify(|s| s.status = Status::Stopped);
                                console
                                    .publish(format!("[LOCAL] Start failed: {e:#}"), "panel", false)
                                    .await;
                                Err(e)
                            }
                        }
                    }
                } else {
                    Ok(if action == "kill" {
                        "Server killed".into()
                    } else {
                        "Server stopped".into()
                    })
                };
                if let Some(reply) = reply.take() {
                    let _ = reply.send(result);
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
                    match attach_running_container(&config, &console, &ctx).await {
                        Ok(r) => {
                            let pid = r.pid;
                            state.send_modify(|s| {
                                s.status = Status::Starting;
                                s.pid = Some(pid);
                                s.started_at = Some(Instant::now());
                            });
                            running = Some(r);
                            lock_state(&paths.state_dir, true).await;
                            spawn_readiness_probe(
                                state.clone(),
                                crate::palworld::rest::RestClient::new(&container_name(
                                    &ctx.instance_id,
                                )),
                                console.clone(),
                                shutdown.clone(),
                            );
                        }
                        Err(e) => {
                            state.send_modify(|s| s.status = Status::Crashed);
                            console
                                .publish(format!("[LOCAL] Reattach failed: {e:#}"), "panel", false)
                                .await;
                            let delay = settings.borrow().auto_restart_delay.max(1);
                            recheck_at =
                                Some(tokio::time::Instant::now() + Duration::from_secs(delay));
                        }
                    }
                    continue;
                }
                let clean = exit.ends_with("(exit code 0)");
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
                recheck_at = Some(tokio::time::Instant::now() + Duration::from_secs(delay));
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
                // Docker recheck: attach when the restart policy revived the
                // container, never start or create anything.
                match attach_running_container(&config, &console, &ctx).await {
                    Ok(r) => {
                        let pid = r.pid;
                        // crash_count is deliberately NOT reset here: the
                        // restart budget counts across revivals.
                        state.send_modify(|s| {
                            s.status = Status::Starting;
                            s.pid = Some(pid);
                            s.started_at = Some(Instant::now());
                        });
                        running = Some(r);
                        lock_state(&paths.state_dir, true).await;
                        spawn_readiness_probe(
                            state.clone(),
                            crate::palworld::rest::RestClient::new(&container_name(
                                &ctx.instance_id,
                            )),
                            console.clone(),
                            shutdown.clone(),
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
                match attach_running_container(&config, &console, &ctx).await {
                    Ok(r) => {
                        let pid = r.pid;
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
                            s.started_at = Some(Instant::now());
                        });
                        running = Some(r);
                        // The pending crash recheck is now moot: this probe
                        // attached first, and a second attach would duplicate
                        // the console plumbing.
                        recheck_at = None;
                        lock_state(&paths.state_dir, true).await;
                        spawn_readiness_probe(
                            state.clone(),
                            crate::palworld::rest::RestClient::new(&container_name(
                                &ctx.instance_id,
                            )),
                            console.clone(),
                            shutdown.clone(),
                        );
                    }
                    Err(_) => { /* genuinely down; stay stopped */ }
                }
            }
        }
    }
}
