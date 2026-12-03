//! Container output pipes: split oversized lines into bounded console
//! events without discarding bytes. Invalid UTF-8 is replaced for the JSON
//! wire protocol; EOF flushes the unterminated last line.

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

use super::console::Console;

pub(crate) async fn read_pipe<R: AsyncRead + Unpin>(
    pipe: R,
    console: Console,
    source: &'static str,
    max: usize,
) {
    let mut reader = BufReader::with_capacity(32 * 1024, pipe);
    let mut pending = Vec::with_capacity(4096);
    loop {
        let buf = match reader.fill_buf().await {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(%e, source, "pipe read failed");
                break;
            }
        };
        if buf.is_empty() {
            break;
        }
        let newline = buf.iter().position(|b| *b == b'\n');
        let take = newline
            .map_or(buf.len(), |i| i + 1)
            .min(max.saturating_sub(pending.len()).max(1));
        pending.extend_from_slice(&buf[..take]);
        reader.consume(take);
        let complete = pending.last() == Some(&b'\n');
        if complete || pending.len() >= max {
            if complete {
                pending.pop();
                if pending.last() == Some(&b'\r') {
                    pending.pop();
                }
            }
            let line = String::from_utf8_lossy(&pending).into_owned();
            console.publish(line, source, !complete).await;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        console
            .publish(
                String::from_utf8_lossy(&pending).into_owned(),
                source,
                false,
            )
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::console::Console;

    fn console(dir: &std::path::Path) -> Console {
        Console::with_journal_root(dir.join("journal"), 128, 65536, 1 << 20)
    }

    #[tokio::test]
    async fn lines_are_leveled_and_replayed() {
        let dir = tempfile::TempDir::new().unwrap();
        let console = console(dir.path());
        read_pipe(
            std::io::Cursor::new("Setting breakpad minidump AppID = 2394010\n[ERROR] boot fail\n"),
            console.clone(),
            "stdout",
            4096,
        )
        .await;
        let tail = console.tail(10);
        assert_eq!(tail.len(), 2, "{:?}", tail);
        assert_eq!(tail[0].level, "info");
        assert_eq!(tail[1].level, "error");
        assert_eq!(console.errors().len(), 1);
    }

    #[tokio::test]
    async fn oversized_lines_chunk_without_loss() {
        let dir = tempfile::TempDir::new().unwrap();
        let console = console(dir.path());
        let long = "x".repeat(10_000);
        read_pipe(
            std::io::Cursor::new(format!("{long}\n")),
            console.clone(),
            "stdout",
            4096,
        )
        .await;
        let joined: String = console
            .replay(None, 100)
            .lines
            .iter()
            .map(|e| e.line.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(joined.chars().filter(|c| *c == 'x').count(), 10_000);
        assert!(console.replay(None, 100).lines.iter().any(|e| e.continued));
    }

    #[tokio::test]
    async fn crlf_and_invalid_utf8_survive() {
        let dir = tempfile::TempDir::new().unwrap();
        let console = console(dir.path());
        read_pipe(
            std::io::Cursor::new(vec![b'a', b'\r', b'\n', 0xFF, b'\n']),
            console.clone(),
            "stdout",
            4096,
        )
        .await;
        let tail = console.tail(10);
        assert_eq!(tail[0].line, "a");
        assert_eq!(tail[1].line.chars().next(), Some('\u{FFFD}'));
    }
}
