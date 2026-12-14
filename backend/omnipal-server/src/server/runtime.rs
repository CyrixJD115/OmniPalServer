//! The running-instance handle: the panel-owned `docker logs -f` reader plus
//! the container name, teardown of the panel's plumbing (drain), the unified
//! exit watcher, and the graceful-to-forced stop ladder.
//!
//! Stop ladder for a Palworld container (none of the game's endpoints save on
//! their own, so the panel always saves first):
//!
//! 0. `docker update --restart=no` — the daemon's restart policy revives a
//!    container after ANY exit (including the game's own graceful one), so a
//!    user stop must neutralise it first or the server races back up. The
//!    next start recreates the container with the configured policy anyway.
//! 0. `docker update --restart=no` — the daemon's restart policy revives a
//!    container after ANY exit (including the game's own graceful one), so a
//!    user stop must neutralise it first or the server races back up. The
//!    next start recreates the container with the configured policy anyway.
//! 1. REST `save` (best effort) → REST `shutdown 1 "<msg>"` (in-game countdown)
//! 2. wait up to `stop_timeout` for the container to exit on its own
//! 3. `docker stop -t <stop_timeout>` (SIGTERM → psp's init.sh term handler)
//! 4. `docker kill` — the `kill` action, or the escalation when stop fails

use anyhow::bail;
use std::time::Duration;
use tokio::process::Child;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::types::ServerSettings;
use crate::docker;
use crate::palworld::rest::RestClient;

/// One running instance: the container name and the panel's logs reader.
pub(super) struct Running {
    pub(super) pid: u32,
    /// When the container's current run began, read from Docker (not when
    /// the panel attached): uptime survives panel restarts and reattaches.
    pub(super) started: std::time::Instant,
    pub(super) kind: RunKind,
}

pub(super) enum RunKind {
    /// The container is the server; this process is only the `docker logs -f`
    /// reader. Its exit means the container stopped streaming (it stopped, or
    /// the daemon restarted it), not that anything of the game is gone.
    Container {
        container: String,
        child: Child,
        readers: Vec<JoinHandle<()>>,
        /// Reports the moment the container stops running, independent of the
        /// logs reader's own lifetime.
        watch: Option<oneshot::Receiver<String>>,
    },
}

/// Tear down the panel's own plumbing around a running instance WITHOUT
/// stopping the container: the daemon's restart policy owns its lifetime.
pub(super) async fn drain(r: Running) {
    let RunKind::Container {
        child, mut readers, ..
    } = r.kind;
    drop(child);
    for mut reader in readers.drain(..) {
        if tokio::time::timeout(Duration::from_secs(5), &mut reader)
            .await
            .is_err()
        {
            reader.abort();
            let _ = reader.await;
        }
    }
}

/// Unified "how did it end" future for the supervisor's exit branch.
pub(super) async fn wait_running(r: &mut Running) -> String {
    let RunKind::Container {
        child,
        container,
        watch,
        ..
    } = &mut r.kind;
    let container = container.clone();
    let reader = child.wait();
    let watch = watch.as_mut();
    tokio::select! {
        // The logs reader ended: either the container stopped (the stream
        // closes with it) or the daemon restarted the container under its
        // policy. Container state decides which.
        _ = reader => {
            match docker::state_and_exit(&container).await {
                Some((status, _)) if status == "running" => "reattach needed".to_string(),
                Some((_, Some(0))) => "container exited (exit code 0)".to_string(),
                Some((_, Some(code))) => format!("container exited (exit code {code})"),
                _ => "container is gone".to_string(),
            }
        }
        msg = async {
            match watch {
                Some(w) => w.await.unwrap_or_else(|_| "container watch ended".into()),
                None => std::future::pending().await,
            }
        } => msg,
    }
}

pub(super) async fn terminate(
    r: &mut Running,
    settings: &ServerSettings,
    rest: &RestClient,
    force: bool,
) -> anyhow::Result<()> {
    let RunKind::Container {
        container, child, ..
    } = &mut r.kind;
    // 0. The restart policy would revive the container after its own exit.
    if let Err(e) = docker::set_restart_policy(container, "no").await {
        tracing::warn!(%e, container, "could not neutralise the restart policy before stopping");
    }
    if force {
        docker::kill(container).await;
        let _ =
            tokio::time::timeout(Duration::from_secs(settings.kill_timeout), child.wait()).await;
        return Ok(());
    }
    // 1. Save, then request a graceful shutdown with an in-game countdown.
    if let Err(e) = rest.save().await {
        tracing::warn!(%e, "REST save before stop failed (server may still be booting)");
    }
    let _ = rest
        .shutdown(1, "Server is shutting down. Save your progress!")
        .await;
    // 2. Give the container the stop budget to exit on its own.
    let exited = tokio::time::timeout(Duration::from_secs(settings.stop_timeout), child.wait())
        .await
        .is_ok();
    if exited && docker::state(container).await.as_deref() != Some("running") {
        return Ok(());
    }
    // 3. docker stop marks the manual stop the restart policy respects and
    //    sends SIGTERM to psp's init.sh (its own term handler saves + shuts
    //    down). Escalate to kill when it fails or hangs.
    if let Err(e) = docker::stop(container, settings.stop_timeout).await {
        tracing::warn!(%e, container, "docker stop failed; escalating");
        docker::kill(container).await;
    }
    if tokio::time::timeout(Duration::from_secs(settings.kill_timeout), child.wait())
        .await
        .is_err()
    {
        docker::kill(container).await;
        let _ =
            tokio::time::timeout(Duration::from_secs(settings.kill_timeout), child.wait()).await;
    }
    if docker::state(container).await.as_deref() == Some("running") {
        bail!("container {container} did not stop");
    }
    Ok(())
}
