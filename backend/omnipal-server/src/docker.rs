//! Docker plumbing shared by the supervisor and the metrics loop:
//! container state inspection, the stop/kill ladder, image builds from the
//! vendored psp-palworld-server tree, container `exec`, named-volume
//! cleanup, and the console bridge (`docker logs -f`).
//!
//! Supervision split: the container's restart policy (`--restart
//! unless-stopped`) owns keeping the server alive across crashes, reboots,
//! and panel restarts. The panel attaches console plumbing, watches
//! container state, and performs start/stop on request. It NEVER revives a
//! stopped container itself — a container that exited stays exited unless
//! the daemon's policy revives it.
//!
//! The game image is psp-palworld-server, built from the vendored tree at
//! `psp_dir` (see `deploy/palworld/PSP_SOURCE.md`); the panel never runs
//! any other image unless the operator overrides it explicitly.

use anyhow::{Context, bail};
use omnipal_core::config::Config;
use omnipal_core::paths::InstancePaths;
use std::collections::BTreeMap;
use std::{process::Stdio, time::Duration};

/// `docker` CLI calls must never hang the supervisor.
const DOCKER_TIMEOUT: Duration = Duration::from_secs(30);

/// Container status of one panel-managed container, or `None` when `docker
/// inspect` fails (daemon down, container removed).
pub async fn state(container: &str) -> Option<String> {
    state_and_exit(container).await.map(|(s, _)| s)
}

/// `(State.Status, State.ExitCode)` for one container. Exit codes are only
/// meaningful once the container has exited.
pub async fn state_and_exit(container: &str) -> Option<(String, Option<i32>)> {
    let output = tokio::time::timeout(
        DOCKER_TIMEOUT,
        tokio::process::Command::new("docker")
            .args([
                "inspect",
                "-f",
                "{{.State.Status}} {{.State.ExitCode}}",
                container,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.split_whitespace();
    let status = parts.next()?.to_string();
    let code = parts.next().and_then(|c| c.parse::<i32>().ok());
    Some((status, code))
}

/// Graceful stop: SIGTERM to the container process, escalating to SIGKILL
/// after `timeout_secs`. Marks the manual stop that `unless-stopped`
/// respects, unlike a process exiting on its own (the policy would restart
/// that).
pub async fn stop(container: &str, timeout_secs: u64) -> anyhow::Result<()> {
    let output = tokio::time::timeout(
        DOCKER_TIMEOUT + Duration::from_secs(timeout_secs),
        tokio::process::Command::new("docker")
            .args(["stop", "-t", &timeout_secs.to_string(), container])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .context("docker stop timed out")?
    .context("failed to run docker stop")?;
    if !output.status.success() {
        bail!(
            "docker stop {} failed: {}",
            container,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// Best-effort SIGKILL of a container (the `kill` action / stop escalation).
pub async fn kill(container: &str) {
    let _ = tokio::time::timeout(
        DOCKER_TIMEOUT,
        tokio::process::Command::new("docker")
            .args(["kill", container])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;
}

/// Change a container's restart policy live (`unless-stopped` | `no` | …)
/// without recreating it. Used before a user-initiated stop: the policy
/// revives a container after ANY exit — including the game's own graceful
/// shutdown — so it must be neutralised first or a "Stop" races the daemon.
pub async fn set_restart_policy(container: &str, policy: &str) -> anyhow::Result<()> {
    let output = tokio::time::timeout(
        DOCKER_TIMEOUT,
        tokio::process::Command::new("docker")
            .args(["update", "--restart", policy, container])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output(),
    )
    .await
    .context("docker update timed out")?
    .context("failed to run docker update")?;
    if !output.status.success() {
        bail!(
            "docker update {} failed: {}",
            container,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// Best-effort removal of a container before `docker run` reuses its name
/// (stopped containers persist, so `docker start` would resurrect stale
/// image/mount configuration).
pub async fn rm(container: &str) {
    let _ = tokio::time::timeout(
        DOCKER_TIMEOUT,
        tokio::process::Command::new("docker")
            .args(["rm", "-f", container])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;
}

/// Remove the instance's game-files named volume (best effort; fails when
/// the volume is still mounted by a running container).
pub async fn remove_volume(volume: &str) {
    let _ = tokio::time::timeout(
        DOCKER_TIMEOUT,
        tokio::process::Command::new("docker")
            .args(["volume", "rm", "-f", volume])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;
}

/// The Docker named volume holding one instance's game files (SteamCMD
/// download, Proton prefix, UE4SS runtime). Game files stay in a volume, not
/// a bind mount, exactly like psp-palworld-server recommends.
pub fn game_volume(instance_id: &str) -> String {
    format!("omnipal-{}-game", instance_id)
}

/// `docker logs -f` reader argv: streams the container's console output
/// (recent history plus follow mode) into the panel's pipe reader. The
/// stream ends when the container stops, which doubles as a stop signal.
pub fn logs_argv(container: &str, tail: u64) -> Vec<std::ffi::OsString> {
    vec![
        "docker".into(),
        "logs".into(),
        "-f".into(),
        "--tail".into(),
        tail.to_string().into(),
        container.into(),
    ]
}

/// Every file Docker sees for one instance: the game volume plus the four
/// panel-owned bind mounts (same layout as psp's own compose file).
pub fn mount_args(
    paths: &InstancePaths,
    allow_host_mounts: bool,
    extra: &[String],
) -> anyhow::Result<Vec<String>> {
    let mut mounts = vec![
        format!("{}:/palworld/Pal/Saved", paths.server.display()),
        format!("{}:/palworld/Pal/Binaries/Win64/Mods", paths.mods.display()),
        format!(
            "{}:/palworld/Pal/Content/Paks/LogicMods",
            paths.logicmods.display()
        ),
        format!("{}:/palworld/nativemods", paths.nativemods.display()),
        format!("{}:/palworld/steamapps", paths.steamapps.display()),
    ];
    for spec in extra {
        let parts: Vec<&str> = spec.split(':').collect();
        anyhow::ensure!(
            (2..=3).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty()),
            "extra mount '{spec}' must look like host:container[:opts]"
        );
        anyhow::ensure!(
            !spec.chars().any(char::is_whitespace),
            "extra mount '{spec}' must not contain whitespace"
        );
        anyhow::ensure!(
            parts[1].starts_with('/'),
            "extra mount '{spec}' container path must be absolute"
        );
        // Host mounts are arbitrary filesystem access: opt-in only.
        if !parts[0].starts_with('/')
            || parts[0].starts_with(omnipal_core::paths::CONTAINER_DATA_DIR)
        {
            // Panel-data relative mounts are always fine.
        } else if !allow_host_mounts {
            anyhow::bail!(
                "extra mount '{spec}' points outside the panel data root; \
                 enable DOCKER_ALLOW_HOST_MOUNTS to allow host paths"
            );
        }
        mounts.push(spec.clone());
    }
    Ok(mounts)
}

/// Whether the docker CLI + daemon are usable at all.
pub async fn available() -> Option<String> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::process::Command::new("docker")
            .arg("version")
            .arg("--format")
            .arg("{{.Server.Version}}")
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        None
    }
}

/// Make sure the game image exists; when it does not, build it from the
/// vendored psp-palworld-server tree, streaming progress into the console.
/// The first build downloads the SteamCMD base image and GE-Proton (~1 GB)
/// and can take many minutes.
pub async fn ensure_image(
    config: &Config,
    image: &str,
    console: &crate::server::Console,
) -> anyhow::Result<()> {
    let inspect = tokio::process::Command::new("docker")
        .args(["image", "inspect", image])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    if inspect.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    let psp_dir = config.psp_dir.clone();
    let dockerfile = psp_dir.join("Dockerfile");
    anyhow::ensure!(
        dockerfile.is_file(),
        "the psp-palworld-server build context is missing at {} (Dockerfile not found); \
         set PSP_DIR to the vendored tree",
        psp_dir.display()
    );
    console
        .publish(
            format!("[LOCAL] Building game image {image} from {} (first build downloads SteamCMD + GE-Proton, this takes a while)…", psp_dir.display()),
            "panel",
            false,
        )
        .await;
    let output = tokio::time::timeout(
        Duration::from_secs(45 * 60),
        tokio::process::Command::new("docker")
            .arg("build")
            .arg("-t")
            .arg(image)
            .arg(&psp_dir)
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| anyhow::anyhow!("docker build timed out (45 min)"))?
    .context("failed to run docker build")?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for line in text.lines().filter(|l| l.contains("ERROR")).take(20) {
        console
            .publish(format!("[LOCAL] {line}"), "panel", false)
            .await;
    }
    if !output.status.success() {
        bail!("docker build for {image} failed (see console for error lines)");
    }
    console
        .publish(format!("[LOCAL] Game image {image} built."), "panel", false)
        .await;
    Ok(())
}

/// One `docker stats --no-stream` call for every running container, mapped
/// by container name → (cpu_percent, memory_mb).
pub async fn stats_all() -> BTreeMap<String, (f64, f64)> {
    let mut map = BTreeMap::new();
    let output = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::process::Command::new("docker")
            .args([
                "stats",
                "--no-stream",
                "--format",
                "{{.Name}}\t{{.MemUsage}}\t{{.CPUPerc}}",
            ])
            .stdin(Stdio::null())
            .output(),
    )
    .await;
    let Ok(Ok(output)) = output else {
        return map;
    };
    if !output.status.success() {
        return map;
    }
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut parts = line.split('\t');
        let (Some(name), Some(mem), Some(cpu)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let memory = parse_docker_memory(mem.split('/').next().unwrap_or("").trim()).unwrap_or(0.0);
        let cpu = cpu
            .trim()
            .trim_end_matches('%')
            .parse::<f64>()
            .unwrap_or(0.0);
        map.insert(name.trim().to_string(), (cpu, memory));
    }
    map
}

fn parse_docker_memory(text: &str) -> Option<f64> {
    let value: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let value: f64 = value.parse().ok()?;
    let scale = if text.contains("GiB") {
        1024.0
    } else if text.contains("MiB") {
        1.0
    } else if text.contains("KiB") {
        1.0 / 1024.0
    } else {
        1.0 / (1024.0 * 1024.0)
    };
    Some(value * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounts_match_the_psp_compose_layout() {
        let paths = InstancePaths::new(std::path::Path::new("/data"), "pals");
        let mounts = mount_args(&paths, false, &[]).unwrap();
        assert!(mounts.contains(&"/data/instances/pals/server:/palworld/Pal/Saved".to_string()));
        assert!(
            mounts.contains(
                &"/data/instances/pals/mods:/palworld/Pal/Binaries/Win64/Mods".to_string()
            )
        );
        assert!(mounts.contains(
            &"/data/instances/pals/logicmods:/palworld/Pal/Content/Paks/LogicMods".to_string()
        ));
        assert!(
            mounts.contains(&"/data/instances/pals/nativemods:/palworld/nativemods".to_string())
        );
        // steamapps is exposed so the panel can read the appmanifest.
        assert!(mounts.contains(&"/data/instances/pals/steamapps:/palworld/steamapps".to_string()));
        // Host mounts need the opt-in.
        assert!(
            mount_args(
                &paths,
                false,
                &["/srv/media:/palworld/media:ro".to_string()]
            )
            .is_err()
        );
        assert!(mount_args(&paths, true, &["/srv/media:/palworld/media:ro".to_string()]).is_ok());
        // Malformed specs are refused either way.
        assert!(mount_args(&paths, true, &["onlyhost".to_string()]).is_err());
        assert!(mount_args(&paths, true, &["/a:b c".to_string()]).is_err());
        assert!(mount_args(&paths, true, &["/a:relative".to_string()]).is_err());
    }

    #[test]
    fn volumes_and_logs_argv() {
        assert_eq!(game_volume("pals"), "omnipal-pals-game");
        let argv = logs_argv("omnipal-pals", 200);
        let plain: Vec<String> = argv
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            plain,
            ["docker", "logs", "-f", "--tail", "200", "omnipal-pals"]
        );
    }

    #[test]
    fn docker_memory_parsing() {
        assert_eq!(parse_docker_memory("123.4MiB"), Some(123.4));
        assert_eq!(parse_docker_memory("1.5GiB"), Some(1536.0));
        assert_eq!(parse_docker_memory("512KiB"), Some(0.5));
    }
}
