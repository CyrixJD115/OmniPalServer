//! File operations on an instance's game volume (`omnipal-<id>-game`, the
//! Docker named volume mounted at `/palworld` in the game container). This
//! is the tree the file explorer's `?root=game` mode browses: UE4SS core
//! files, PalDefender's config tree, `d3d9.dll`, and every other
//! Win64-level file live there — none of it is reachable through the
//! panel-owned bind mounts.
//!
//! The panel cannot simply open the volume's host Mountpoint: in the
//! compose deployment the panel container does not see
//! `/var/lib/docker/volumes/...` at all, and even a native panel would
//! bypass the daemon's ownership model. So every operation goes through
//! the Docker CLI, exactly like the supervisor:
//!
//! - running container  -> `docker exec` straight into it (fast path)
//! - stopped container  -> a short-lived `docker run --rm` helper with the
//!   game volume mounted at `/game` and `--entrypoint /bin/sh`, so psp's
//!   install/init pipeline never runs
//!
//! SECURITY: client paths never touch a shell string. Every operation is a
//! FIXED `sh -c` template that reads its arguments positionally (`"$1"`,
//! `"$2"`), and paths travel as separate argv elements; `validate_rel`
//! refuses absolute paths and dot segments up front, so a request can only
//! address paths under the game root. Within the volume the game's own
//! content is the trust boundary: a FILE_WRITE holder is already allowed
//! to replace the game's binaries through the panel-owned `mods/` bind,
//! so browsing the rest of the volume adds no new capability.
//!
//! File ops run as the panel's own uid/gid (the PUID/PGID pair the game
//! containers receive, zero mapped to 1000 like the supervisor does), so
//! files written here stay mutually writable with the game.

use omnipal_core::config::Config;
use omnipal_core::error::ApiError;
use std::{process::Stdio, time::Duration};

/// The docker CLI must never hang an API request for long.
const CLI_TIMEOUT: Duration = Duration::from_secs(30);
/// Writes (uploads up to 100 MiB over stdin through the CLI) get a longer leash.
const WRITE_TIMEOUT: Duration = Duration::from_secs(120);

/// Sentinel exit codes the fixed `sh` templates return so the caller can
/// distinguish failure modes without parsing stderr prose.
pub mod code {
    pub const NOT_FOUND: i32 = 2;
    pub const NOT_DIR: i32 = 3;
    pub const IS_DIR: i32 = 4;
    pub const SYMLINK: i32 = 5;
    pub const EXISTS: i32 = 6;
    pub const DEST_EXISTS: i32 = 7;
    pub const DIR_NOT_EMPTY: i32 = 8;
    pub const DIR_EMPTY: i32 = 9;
}

/// The fixed `sh -c` templates. Arguments are positional (`$1`, `$2`);
/// `sh` itself is passed as `$0` by [`GameBackend::shell_argv`].
pub mod templates {
    /// List one directory: type, size, mtime (epoch, fractional), name —
    /// tab-separated, GNU find. Symlinks report type `l`.
    pub const LIST: &str = r#"if [ ! -e "$1" ]; then exit 2; fi
if [ ! -d "$1" ]; then exit 3; fi
/usr/bin/find "$1" -maxdepth 1 -mindepth 1 -printf '%y\t%s\t%T@\t%f\n'"#;
    /// Stat one regular file: its size in bytes on stdout.
    pub const STAT: &str = r#"if [ ! -e "$1" ]; then exit 2; fi
if [ -L "$1" ]; then exit 5; fi
if [ -d "$1" ]; then exit 4; fi
/usr/bin/stat -c %s "$1""#;
    /// Prepare a write: create the parent directory, refuse a directory target.
    pub const PREP_WRITE: &str = r#"/bin/mkdir -p -- "$(dirname -- "$1")"
if [ -d "$1" ]; then exit 4; fi"#;
    /// Write stdin to one file (reads from the CLI's stdin pipe).
    pub const WRITE: &str = r#"cat > "$1""#;
    /// Probe whether a path exists (exit 6) — upload collision check.
    pub const NOT_EXISTS: &str = r#"if [ -e "$1" ]; then exit 6; fi"#;
    /// Create a directory (parents included), refusing an existing target.
    pub const MKDIR: &str = r#"if [ -e "$1" ]; then exit 6; fi
/bin/mkdir -p -- "$1""#;
    /// Rename/move within the volume; the destination must not exist.
    pub const RENAME: &str = r#"if [ ! -e "$1" ]; then exit 2; fi
if [ -e "$2" ]; then exit 7; fi
/bin/mv -- "$1" "$2""#;
    /// Delete probe: exit 0 = file/symlink, 9 = EMPTY directory,
    /// 8 = non-empty directory (the caller decides on recursion).
    pub const DELETE_PROBE: &str = r#"if [ ! -e "$1" ]; then exit 2; fi
if [ -L "$1" ] || [ ! -d "$1" ]; then exit 0; fi
if [ -z "$(/bin/ls -A -- "$1")" ]; then exit 9; fi
exit 8"#;
    /// The newest *.log directly inside `$1` (mtimed), empty stdout when
    /// the directory holds none. Used for PalDefender's Logs/ dir.
    pub const NEWEST_LOG: &str = r#"ls -1t -- "$1"/*.log 2>/dev/null | head -n 1"#;
}

/// How file operations reach the game volume for one instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameBackend {
    /// The game container is running: exec straight into it.
    Exec { container: String },
    /// The container is stopped (or gone): a helper container mounts the
    /// volume at `/game`.
    Run { volume: String, image: String },
}

impl GameBackend {
    /// Pick the backend for one instance: exec while the container runs,
    /// the volume-mounting helper otherwise. The helper needs an image to
    /// run — the instance's override or the panel default (the vendored
    /// psp build is always present once anything was ever started).
    pub async fn resolve(config: &Config, record: &crate::instances::InstanceRecord) -> Self {
        let container = crate::instances::container_name(&record.id);
        if crate::docker::state(&container).await.as_deref() == Some("running") {
            return Self::Exec { container };
        }
        let image = record
            .docker
            .as_ref()
            .and_then(|d| d.image.clone())
            .unwrap_or_else(|| config.docker_image.clone());
        Self::Run {
            volume: crate::docker::game_volume(&record.id),
            image,
        }
    }

    /// The in-container root this backend addresses: the game container
    /// mounts the volume at `/palworld`, the helper at `/game`.
    pub fn root(&self) -> &'static str {
        match self {
            Self::Exec { .. } => "/palworld",
            Self::Run { .. } => "/game",
        }
    }

    /// Join a validated relative path under the backend's root.
    pub fn target(&self, rel: &str) -> String {
        let root = self.root().trim_end_matches('/');
        if rel.is_empty() {
            root.to_owned()
        } else {
            format!("{root}/{}", rel.trim_end_matches('/'))
        }
    }

    /// The panel's own uid/gid (0 mapped to the conventional 1000 pair,
    /// same rule the supervisor applies to PUID/PGID).
    fn uid_gid() -> String {
        #[cfg(unix)]
        {
            let sanitize = |v: u32| if v == 0 { 1000 } else { v };
            format!(
                "{}:{}",
                sanitize(nix::unistd::getuid().as_raw()),
                sanitize(nix::unistd::getgid().as_raw())
            )
        }
        #[cfg(not(unix))]
        {
            "1000:1000".to_owned()
        }
    }

    /// argv for a fixed `sh -c` template with positional path arguments.
    /// `-i` keeps the CLI's stdin connected: without it, the write
    /// template's `cat > "$1"` never sees the piped bytes and lands an
    /// EMPTY file. Templates that never read stdin are unaffected (their
    /// stdin is /dev/null → immediate EOF).
    pub fn shell_argv(&self, template: &str, args: &[&str]) -> Vec<std::ffi::OsString> {
        let mut argv = match self {
            Self::Exec { container } => vec![
                "docker".into(),
                "exec".into(),
                "-i".into(),
                "-u".into(),
                Self::uid_gid().into(),
                container.clone().into(),
                "/bin/sh".into(),
                "-c".into(),
                template.into(),
                "sh".into(),
            ],
            Self::Run { volume, image } => vec![
                "docker".into(),
                "run".into(),
                "--rm".into(),
                "-i".into(),
                "-u".into(),
                Self::uid_gid().into(),
                "-v".into(),
                format!("{volume}:/game").into(),
                "--entrypoint".into(),
                "/bin/sh".into(),
                image.clone().into(),
                "-c".into(),
                template.into(),
                "sh".into(),
            ],
        };
        argv.extend(args.iter().map(Into::into));
        argv
    }

    /// argv for one binary invoked directly (no shell): `cat` for
    /// downloads, `rm` for deletes.
    pub fn plain_argv(&self, bin: &str, args: &[&str]) -> Vec<std::ffi::OsString> {
        let mut argv = match self {
            Self::Exec { container } => vec![
                "docker".into(),
                "exec".into(),
                "-u".into(),
                Self::uid_gid().into(),
                container.clone().into(),
                bin.into(),
            ],
            Self::Run { volume, image } => vec![
                "docker".into(),
                "run".into(),
                "--rm".into(),
                "-u".into(),
                Self::uid_gid().into(),
                "-v".into(),
                format!("{volume}:/game").into(),
                "--entrypoint".into(),
                bin.into(),
                image.clone().into(),
            ],
        };
        argv.extend(args.iter().map(Into::into));
        argv
    }

    fn command(argv: &[std::ffi::OsString]) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]).kill_on_drop(true);
        cmd
    }

    /// Run one argv to completion (stdin nulled) and collect its output.
    pub async fn run(&self, argv: Vec<std::ffi::OsString>) -> anyhow::Result<RunOutput> {
        Self::collect(argv, CLI_TIMEOUT, None).await
    }

    /// Run one argv, feeding `bytes` through its stdin (`cat > file`).
    pub async fn run_stdin(
        &self,
        argv: Vec<std::ffi::OsString>,
        bytes: &[u8],
    ) -> anyhow::Result<RunOutput> {
        Self::collect(argv, WRITE_TIMEOUT, Some(bytes)).await
    }

    async fn collect(
        argv: Vec<std::ffi::OsString>,
        timeout: Duration,
        stdin_bytes: Option<&[u8]>,
    ) -> anyhow::Result<RunOutput> {
        let fut = async {
            let mut cmd = Self::command(&argv);
            cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
            if stdin_bytes.is_some() {
                cmd.stdin(Stdio::piped());
            } else {
                cmd.stdin(Stdio::null());
            }
            let mut child = cmd.spawn()?;
            if let Some(bytes) = stdin_bytes {
                use tokio::io::AsyncWriteExt;
                let mut stdin = child
                    .stdin
                    .take()
                    .ok_or_else(|| anyhow::anyhow!("docker: stdin unavailable"))?;
                stdin.write_all(bytes).await?;
                stdin.shutdown().await?;
                drop(stdin);
            }
            let out = child.wait_with_output().await?;
            Ok(RunOutput {
                code: out.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            })
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| anyhow::anyhow!("docker file operation timed out"))?
    }

    /// Spawn one argv for streaming output (downloads); the caller owns the
    /// child. `kill_on_drop` keeps a hung `docker` CLI from outliving the
    /// request when the response stream is cancelled.
    pub async fn spawn(
        &self,
        argv: Vec<std::ffi::OsString>,
    ) -> anyhow::Result<tokio::process::Child> {
        let mut cmd = Self::command(&argv);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(cmd.spawn()?)
    }
}

/// `(exit code, stdout, stderr)` of one CLI invocation.
pub struct RunOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Map a non-zero template exit code to the API error it means. Unknown
/// codes are docker-level failures (daemon down, image missing, exec
/// raced a stop): surface the CLI's own last stderr line.
pub fn exit_to_api(code: i32, stderr: &str) -> ApiError {
    match code {
        code::NOT_FOUND => ApiError::missing("Path not found"),
        code::NOT_DIR => ApiError::bad("Not a directory"),
        code::IS_DIR => ApiError::bad("That path is a directory"),
        code::SYMLINK => ApiError::bad("Symlinks are not allowed"),
        code::EXISTS => ApiError::conflict("That path already exists"),
        code::DEST_EXISTS => {
            ApiError::conflict("A file or directory already exists at the destination")
        }
        code::DIR_NOT_EMPTY => ApiError::bad(
            "Directory is not empty — pass ?recursive=true&confirm=true to delete it with all contents",
        ),
        _ => {
            let line = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("no output")
                .trim();
            let tail: String = line.chars().take(200).collect();
            ApiError::bad(format!("Game volume operation failed: {tail}"))
        }
    }
}

/// Confine a client-supplied relative path for the game root: backslashes
/// fold to `/`, trailing slashes are cosmetic, and absolute paths or dot
/// segments (`.`/`..`) are refused — the same rules `safe_path` enforces
/// for the panel root. Returns the normalized relative path ('' = root).
pub fn validate_rel(rel: &str) -> Result<String, ApiError> {
    let norm = rel.replace('\\', "/");
    let norm = norm.trim_end_matches('/');
    let path = std::path::Path::new(norm);
    if path.is_absolute()
        || path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(ApiError::bad("Invalid path"));
    }
    Ok(norm.to_owned())
}

/// Parse one `find -printf '%y\t%s\t%T@\t%f\n'` line per entry into
/// `(is_dir, name, size, modified_secs)`. Malformed lines are skipped;
/// names containing tabs survive (`splitn` keeps the tail as the name) —
/// only embedded newlines break the format.
pub fn parse_find_listing(stdout: &str) -> Vec<(bool, String, u64, u64)> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(4, '\t');
        let (Some(kind), Some(size), Some(mtime), Some(name)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(size), Ok(mtime)) = (size.parse::<u64>(), mtime.parse::<f64>()) else {
            continue;
        };
        let modified = if mtime > 0.0 { mtime.floor() as u64 } else { 0 };
        out.push((kind == "d", name.to_owned(), size, modified));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exec() -> GameBackend {
        GameBackend::Exec {
            container: "omnipal-pals".into(),
        }
    }

    fn run() -> GameBackend {
        GameBackend::Run {
            volume: "omnipal-pals-game".into(),
            image: "omnipal-palworld:custom".into(),
        }
    }

    #[test]
    fn roots_and_targets_match_the_mount_layout() {
        assert_eq!(exec().root(), "/palworld");
        assert_eq!(run().root(), "/game");
        assert_eq!(exec().target(""), "/palworld");
        assert_eq!(
            exec().target("Pal/Binaries/Win64"),
            "/palworld/Pal/Binaries/Win64"
        );
        assert_eq!(run().target("PalDefender/Config.json"), "/game/PalDefender/Config.json");
    }

    #[test]
    fn exec_argv_is_shell_free_and_positional() {
        let argv = exec().shell_argv(templates::LIST, &["/palworld/Pal"]);
        let plain: Vec<String> = argv
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        // The path is a separate argv element AFTER the template + $0: it
        // can never alter the command itself. `-i` must be present or the
        // write template's `cat > "$1"` never receives the piped bytes.
        assert_eq!(
            plain,
            vec![
                "docker",
                "exec",
                "-i",
                "-u",
                &plain[4], // uid:gid resolved at runtime
                "omnipal-pals",
                "/bin/sh",
                "-c",
                templates::LIST,
                "sh",
                "/palworld/Pal",
            ]
        );
    }

    #[test]
    fn run_argv_overrides_the_entrypoint_and_mounts_the_volume() {
        let argv = run().shell_argv(templates::MKDIR, &["/game/x"]);
        let plain: Vec<String> = argv
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(plain.contains(&"--rm".to_string()));
        // Same stdin contract as exec: writes die without -i.
        assert!(plain.contains(&"-i".to_string()));
        assert!(plain.contains(&"omnipal-pals-game:/game".to_string()));
        let ep = plain.iter().position(|a| a == "--entrypoint").unwrap();
        assert_eq!(plain[ep + 1], "/bin/sh");
        assert_eq!(plain.last().map(String::as_str), Some("/game/x"));
    }

    #[test]
    fn plain_argv_downloads_through_cat() {
        let argv = exec().plain_argv("/bin/cat", &["--", "/palworld/d3d9.dll"]);
        let plain: Vec<String> = argv
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(plain.starts_with(&["docker", "exec", "-u"].map(String::from)));
        assert!(plain.contains(&"/bin/cat".to_string()));
        assert_eq!(plain.last().map(String::as_str), Some("/palworld/d3d9.dll"));
    }

    #[test]
    fn validate_rel_rejects_traversal_and_absolute_paths() {
        assert_eq!(validate_rel("Pal/Binaries").unwrap(), "Pal/Binaries");
        assert_eq!(validate_rel("Pal/Binaries/").unwrap(), "Pal/Binaries");
        assert_eq!(validate_rel("Pal\\Binaries").unwrap(), "Pal/Binaries");
        assert_eq!(validate_rel("").unwrap(), "");
        // Interior `.` segments normalize away harmlessly (Rust's Components
        // drops them), matching `safe_path` on the panel root; everything
        // that could escape is still refused.
        for bad in ["/etc/passwd", "..", "Pal/../..", "./x", "Pal/../Win64"] {
            assert!(validate_rel(bad).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn find_listing_parses_dirs_files_and_symlinks() {
        let out = concat!(
            "d\t4096\t1733330400.1234567\tPal\n",
            "f\t20480\t1733330401\tConfig.json\n",
            "l\t11\t1733330402.5\tlink.dll\n",
            "garbage line without tabs\n",
        );
        let parsed = parse_find_listing(out);
        assert_eq!(
            parsed,
            vec![
                (true, "Pal".to_owned(), 4096, 1733330400),
                (false, "Config.json".to_owned(), 20480, 1733330401),
                (false, "link.dll".to_owned(), 11, 1733330402),
            ]
        );
    }

    #[test]
    fn exit_codes_map_to_api_errors() {
        assert_eq!(exit_to_api(code::NOT_FOUND, "").status.as_u16(), 404);
        assert_eq!(exit_to_api(code::NOT_DIR, "").status.as_u16(), 400);
        assert_eq!(exit_to_api(code::EXISTS, "").status.as_u16(), 409);
        assert_eq!(exit_to_api(code::DEST_EXISTS, "").status.as_u16(), 409);
        // Unknown codes surface the CLI's own message (daemon down, image
        // missing, exec raced a stop...).
        let e = exit_to_api(125, "docker: Error response from daemon: container is not running\n");
        assert!(e.message.contains("container is not running"));
    }

    /// The templates are real POSIX sh scripts: execute them against a
    /// scratch tree on the host to prove the exit-code contract the
    /// explorer relies on. Skipped when the container-style binary paths
    /// (`/usr/bin/find`, `/bin/ls`, ...) don't exist on this host.
    #[test]
    fn templates_execute_with_the_documented_exit_codes() {
        for bin in [
            "/bin/sh",
            "/usr/bin/find",
            "/usr/bin/stat",
            "/bin/mkdir",
            "/bin/mv",
            "/bin/rm",
            "/bin/ls",
        ] {
            if !std::path::Path::new(bin).exists() {
                eprintln!("skipping: {bin} not present on this host");
                return;
            }
        }
        let sh = |template: &str, args: &[&str], input: Option<&[u8]>| {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let mut cmd = Command::new("/bin/sh");
            cmd.arg("-c")
                .arg(template)
                .arg("sh")
                .args(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if input.is_some() {
                cmd.stdin(Stdio::piped());
            } else {
                cmd.stdin(Stdio::null());
            }
            let mut child = cmd.spawn().expect("spawn sh");
            if let Some(bytes) = input {
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(bytes)
                    .expect("write stdin");
            }
            let out = child.wait_with_output().expect("wait sh");
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
            )
        };
        let dir = tempfile::tempdir().unwrap();
        let p = |rel: &str| dir.path().join(rel).to_string_lossy().into_owned();
        std::fs::create_dir_all(dir.path().join("Pal/Binaries/Win64/PalDefender")).unwrap();
        std::fs::write(dir.path().join("Pal/Binaries/Win64/d3d9.dll"), b"MZ fake dll").unwrap();
        std::fs::write(
            dir.path().join("Pal/Binaries/Win64/PalDefender/Config.json"),
            b"{}",
        )
        .unwrap();

        // LIST: a dir lists its children (tab-separated, parseable); a
        // missing path and a file path carry the sentinel codes.
        let (c, out) = sh(templates::LIST, &[&p("Pal/Binaries/Win64")], None);
        assert_eq!(c, 0);
        let parsed = parse_find_listing(&out);
        assert_eq!(parsed.len(), 2, "{out}");
        let defender = parsed.iter().find(|(_, n, _, _)| n == "PalDefender").unwrap();
        assert!(defender.0, "PalDefender must list as a directory");
        let dll = parsed.iter().find(|(_, n, _, _)| n == "d3d9.dll").unwrap();
        assert_eq!(dll.2, 11, "byte size must survive the round trip");
        assert_eq!(sh(templates::LIST, &["/nonexistent/xyz"], None).0, code::NOT_FOUND);
        assert_eq!(sh(templates::LIST, &[&p("Pal/Binaries/Win64/d3d9.dll")], None).0, code::NOT_DIR);

        // STAT: size on stdout; directories and missing paths refuse.
        let (c, out) = sh(templates::STAT, &[&p("Pal/Binaries/Win64/d3d9.dll")], None);
        assert_eq!((c, out.trim().to_owned()), (0, "11".to_owned()));
        assert_eq!(sh(templates::STAT, &[&p("Pal/Binaries/Win64")], None).0, code::IS_DIR);
        assert_eq!(sh(templates::STAT, &["/nonexistent/xyz"], None).0, code::NOT_FOUND);

        // PREP_WRITE + WRITE: parents are created and stdin lands in the file.
        let target = p("Pal/Binaries/Win64/PalDefender/nested/new.json");
        assert_eq!(sh(templates::PREP_WRITE, &[&target], None).0, 0);
        let (c, _) = sh(templates::WRITE, &[&target], Some(br#"{"a":1}"#));
        assert_eq!(c, 0);
        assert_eq!(std::fs::read_to_string(dir.path().join("Pal/Binaries/Win64/PalDefender/nested/new.json")).unwrap(), r#"{"a":1}"#);
        // PREP_WRITE refuses a directory target.
        assert_eq!(sh(templates::PREP_WRITE, &[&p("Pal/Binaries/Win64")], None).0, code::IS_DIR);

        // MKDIR: creates, then conflicts on the second call.
        let pd = p("Pal/Binaries/Win64/PalDefender");
        assert_eq!(sh(templates::MKDIR, &[&p("Pal/Binaries/Win64/PalDefender/Plugins")], None).0, 0);
        assert_eq!(sh(templates::MKDIR, &[&p("Pal/Binaries/Win64/PalDefender/Plugins")], None).0, code::EXISTS);

        // RENAME: ok; missing source and existing destination refuse.
        let cfg = p("Pal/Binaries/Win64/PalDefender/Config.json");
        let ban = p("Pal/Binaries/Win64/PalDefender/Banlist.json");
        assert_eq!(sh(templates::RENAME, &[&cfg, &ban], None).0, 0);
        assert_eq!(
            sh(templates::RENAME, &[&p("Pal/Binaries/Win64/PalDefender/Gone.json"), &ban], None).0,
            code::NOT_FOUND
        );
        // Moving back restores the layout, then a collision is refused.
        assert_eq!(sh(templates::RENAME, &[&ban, &cfg], None).0, 0);
        std::fs::write(dir.path().join("Pal/Binaries/Win64/PalDefender/WhiteList.json"), b"[]").unwrap();
        let wl = p("Pal/Binaries/Win64/PalDefender/WhiteList.json");
        assert_eq!(sh(templates::RENAME, &[&cfg, &wl], None).0, code::DEST_EXISTS);

        // DELETE_PROBE: file → 0, EMPTY dir → 9, non-empty dir → 8.
        std::fs::create_dir(dir.path().join("Pal/Binaries/Win64/PalDefender/Empty")).unwrap();
        assert_eq!(sh(templates::DELETE_PROBE, &[&wl], None).0, 0);
        assert_eq!(sh(templates::DELETE_PROBE, &[&p("Pal/Binaries/Win64/PalDefender/Empty")], None).0, code::DIR_EMPTY);
        assert_eq!(sh(templates::DELETE_PROBE, &[&pd], None).0, code::DIR_NOT_EMPTY);
        assert_eq!(sh(templates::DELETE_PROBE, &["/nonexistent/xyz"], None).0, code::NOT_FOUND);
        // The plain rm argv finishes what the probe allows.
        let rm = |args: &[&str]| {
            use std::process::Command;
            let out = Command::new("/bin/rm").args(args).output().unwrap();
            out.status.code().unwrap_or(-1)
        };
        assert_eq!(rm(&["-f", "--", &wl]), 0);
        assert_eq!(rm(&["-rf", "--", &pd]), 0);
        assert!(!dir.path().join("Pal/Binaries/Win64/PalDefender").exists());
    }

    /// NEWEST_LOG resolves the newest *.log in a directory (PalDefender's
    /// Logs/), empty stdout when there is none — executed for real.
    #[test]
    fn newest_log_template_picks_the_newest_log() {
        if !std::path::Path::new("/bin/sh").exists() || !std::path::Path::new("/bin/ls").exists() {
            eprintln!("skipping: /bin/sh or /bin/ls missing");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("PalDefender/Logs");
        std::fs::create_dir_all(&logs).unwrap();
        // Run via the same sh -c invocation shape the backend uses.
        let sh = |args: &[&str]| {
            use std::process::{Command, Stdio};
            let out = Command::new("/bin/sh")
                .arg("-c")
                .arg(templates::NEWEST_LOG)
                .arg("sh")
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
            )
        };
        let p = |rel: &str| dir.path().join(rel).to_string_lossy().into_owned();
        // No logs yet: empty stdout, exit 0.
        let (c, out) = sh(&[&p("PalDefender/Logs")]);
        assert_eq!((c, out.trim().is_empty()), (0, true));
        std::fs::write(logs.join("old.log"), "older").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(logs.join("new.log"), "newer").unwrap();
        let (c, out) = sh(&[&p("PalDefender/Logs")]);
        assert_eq!(c, 0);
        assert!(out.trim().ends_with("new.log"), "{out}");
        // A logless directory stays empty rather than erroring.
        std::fs::create_dir_all(dir.path().join("Logs2")).unwrap();
        let (c, out) = sh(&[&p("Logs2")]);
        assert_eq!((c, out.trim().is_empty()), (0, true));
    }
}
