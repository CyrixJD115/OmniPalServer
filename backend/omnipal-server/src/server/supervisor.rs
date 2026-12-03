//! The supervisor event loop: exclusively owns the single running instance,
//! services control actions (start/stop/kill/restart/update/adopt/settings/
//! shutdown), reacts to container exits, and schedules the docker recheck
//! timer. Also persists the console lock state.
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
    // One-shot update request consumed by the next launch.
    let mut pending_update: UpdateMode = UpdateMode::Keep;
    lock_state(&paths.state_dir, false).await;
    loop {
        enum Wake {
            Control(Option<Control>),
            /// Human-readable description of how the container ended.
            Exit(String),
            Recheck,
            Shutdown,
        }
        let wake = tokio::select! {
            biased;
            _ = shutdown.cancelled() => Wake::Shutdown,
            c = controls.recv() => Wake::Control(c),
            exit = async { match running.as_mut() { Some(r) => wait_running(r).await, None => std::future::pending().await } } => Wake::Exit(exit),
            _ = async { match recheck_at { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } } => Wake::Recheck,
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
                                s.status = Status::Running;
                                s.pid = Some(pid);
                                s.started_at = Some(Instant::now());
                                s.crash_count = 0;
                            });
                            running = Some(r);
                            lock_state(&paths.state_dir, true).await;
                            Ok(format!(
                                "Adopted running container {} (logs reader PID: {pid})",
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
                        let update = std::mem::replace(&mut pending_update, UpdateMode::Keep);
                        match launch(&config, &current, &ctx, &console, update).await {
                            Ok(r) => {
                                let pid = r.pid;
                                state.send_modify(|s| {
                                    s.status = Status::Running;
                                    s.pid = Some(pid);
                                    s.started_at = Some(Instant::now());
                                });
                                running = Some(r);
                                lock_state(&paths.state_dir, true).await;
                                Ok(format!("Container started (logs reader PID: {pid})"))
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
                let _ = reply.send(result);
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
                                s.status = Status::Running;
                                s.pid = Some(pid);
                                s.started_at = Some(Instant::now());
                            });
                            running = Some(r);
                            lock_state(&paths.state_dir, true).await;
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
                            s.status = Status::Running;
                            s.pid = Some(pid);
                            s.started_at = Some(Instant::now());
                        });
                        running = Some(r);
                        lock_state(&paths.state_dir, true).await;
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
        }
    }
}
