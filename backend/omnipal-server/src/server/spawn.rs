//! Spawning the panel-owned `docker logs -f` reader and wiring its stdio
//! into the console.

use anyhow::Context;
use std::process::Stdio;
use tokio::process::Command;

use super::console::Console;
use super::pipes::read_pipe;
use super::runtime::{RunKind, Running};

/// Spawn one `docker logs -f` reader for `container` and wire its output
/// into the console. `watch` reports the container's actual exit.
pub(super) async fn spawn_logs_reader(
    console: &Console,
    container: String,
    argv: Vec<std::ffi::OsString>,
    max_line: usize,
    watch: oneshot::Receiver<String>,
) -> anyhow::Result<Running> {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .with_context(|| format!("start docker logs reader for {container}"))?;
    let pid = child.id().context("logs reader has no PID")?;
    let stdout = child.stdout.take().context("missing stdout")?;
    let stderr = child.stderr.take().context("missing stderr")?;
    let readers = vec![
        tokio::spawn(read_pipe(stdout, console.clone(), "stdout", max_line)),
        tokio::spawn(read_pipe(stderr, console.clone(), "stderr", max_line)),
    ];
    tracing::info!(pid, container = %container, "console attached to container");
    Ok(Running {
        pid,
        started: std::time::Instant::now(),
        kind: RunKind::Container {
            container,
            child,
            readers,
            watch: Some(watch),
        },
    })
}

use tokio::sync::oneshot;
