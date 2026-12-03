//! Hook phases: `announce` (in-game via the game REST API), `wait`,
//! `comment`, and the opt-in `command` shell runner.

use super::service::Backups;
use super::types::Hook;
use crate::server::Status;
use anyhow::{Context, ensure};
use serde_json::json;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

impl Backups {
    pub(super) async fn phase(
        &self,
        phase: &str,
        entries: &[Hook],
        dry_run: bool,
    ) -> anyhow::Result<()> {
        let mut first_error = None;
        for h in entries {
            self.emit(
                json!({"type":"output","stream":phase,"line":format!("[{}] {}",h.r#type,h.text())}),
            );
            if dry_run {
                continue;
            }
            let result = match h.r#type.as_str() {
                "comment" => Ok(()),
                "wait" => {
                    let secs = h
                        .value
                        .as_u64()
                        .or_else(|| h.value.as_str()?.parse().ok())
                        .context("invalid wait")?;
                    tokio::select! {_=self.shutdown.cancelled()=>Err(anyhow::anyhow!("Shutdown requested")),_=tokio::time::sleep(Duration::from_secs(secs))=>Ok(())}
                }
                "announce" => {
                    if self.server.snapshot().status == Status::Running {
                        self.rest.announce(&h.text()).await
                    } else {
                        Ok(())
                    }
                }
                "command" => self
                    .shell(&h.text(), phase, 300)
                    .await
                    .and_then(|(code, _)| {
                        ensure!(code == 0, "Hook command exited with {code}");
                        Ok(())
                    }),
                _ => Err(anyhow::anyhow!("Invalid hook type")),
            };
            if let Err(e) = result {
                if phase == "pre" {
                    return Err(e);
                }
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
        if let Some(e) = first_error {
            Err(e)
        } else {
            Ok(())
        }
    }

    pub async fn shell(
        &self,
        command: &str,
        phase: &str,
        timeout_secs: u64,
    ) -> anyhow::Result<(i32, String)> {
        // `command` hooks run arbitrary shell inside the panel container, so
        // they sit behind an explicit operator opt-in; announce/wait/comment
        // hooks are unaffected. This gates scheduled runs and the test
        // endpoint alike, because both funnel through here.
        anyhow::ensure!(
            self.config.backup_hooks_enabled,
            "Backup command hooks are disabled on this host (BACKUP_HOOKS_ENABLED=false); \
             announce/wait/comment hooks keep working"
        );
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", command]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", command]);
            c
        };
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd.spawn()?;
        let pid = child.id();
        let out = child.stdout.take().context("missing stdout")?;
        let err = child.stderr.take().context("missing stderr")?;
        let service = self.clone();
        let phase = phase.to_owned();
        let mut readers = tokio::spawn(async move {
            async fn read<R: tokio::io::AsyncRead + Unpin>(
                r: R,
                service: &Backups,
                phase: &str,
            ) -> anyhow::Result<String> {
                let mut reader = BufReader::new(r);
                let mut output = String::new();
                let mut chunk = Vec::with_capacity(4096);
                loop {
                    let buf = reader.fill_buf().await?;
                    if buf.is_empty() {
                        break;
                    }
                    let n = buf
                        .iter()
                        .position(|b| *b == b'\n')
                        .map_or(buf.len(), |i| i + 1)
                        .min(65536 - chunk.len());
                    chunk.extend_from_slice(&buf[..n]);
                    reader.consume(n);
                    if chunk.last() == Some(&b'\n') || chunk.len() == 65536 {
                        let text = String::from_utf8_lossy(&chunk);
                        service.emit(json!({"type":"output","stream":phase,"line":text.trim_end_matches(['\r','\n'])}));
                        if output.len() < 2000 {
                            output.extend(text.chars().take(2000 - output.len()));
                        }
                        chunk.clear();
                    }
                }
                if !chunk.is_empty() {
                    let text = String::from_utf8_lossy(&chunk);
                    service.emit(json!({"type":"output","stream":phase,"line":text}));
                    if output.len() < 2000 {
                        output.extend(text.chars().take(2000 - output.len()));
                    }
                }
                Ok(output)
            }
            let (a, b) =
                tokio::try_join!(read(out, &service, &phase), read(err, &service, &phase))?;
            Ok::<_, anyhow::Error>(format!("{a}{b}"))
        });
        let result = tokio::select! {
            _=self.shutdown.cancelled()=>Err(anyhow::anyhow!("Shutdown requested")),
            result=tokio::time::timeout(Duration::from_secs(timeout_secs),async {let status=child.wait().await?;let output=(&mut readers).await??;Ok::<_,anyhow::Error>((status.code().unwrap_or(-1),output))})=>match result {Ok(result)=>result,Err(_)=>Err(anyhow::anyhow!("Hook command timed out"))},
        };
        #[cfg(unix)]
        if let Some(pid) = pid {
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(pid as i32),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
        if result.is_err() {
            let _ = child.kill().await;
            readers.abort();
            let _ = readers.await;
        }
        result
    }
}
