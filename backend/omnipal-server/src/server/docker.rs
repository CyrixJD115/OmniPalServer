//! Docker deployment plumbing: the detached `docker run` argv builder for a
//! psp-palworld-server container, the container state monitor, and attaching
//! the console to a running container.

use omnipal_core::config::Config;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::console::Console;
use super::runtime::Running;
use super::spawn::spawn_logs_reader;
use super::types::{LaunchContext, ServerSettings};
use crate::docker;
use crate::instances::container_name;
use crate::palworld::container_env::{ContainerEnv, UpdateMode};

/// Seconds `docker stop` gives the container before SIGKILL: psp's init.sh
/// term handler needs time to save and shut the server down.
fn stop_grace(settings: &ServerSettings) -> u64 {
    settings.stop_timeout + settings.kill_timeout
}

/// Everything that decides how the container is created, separate from the
/// `docker run` argv so tests can inspect it.
pub(super) struct RunSpec {
    pub container: String,
    pub image: String,
    pub restart: &'static str,
    pub memory_mb: Option<u64>,
    pub cpus: Option<f64>,
    pub game_port: u16,
    pub query_port: u16,
    /// Publish the ports on this IP only; None = every interface.
    pub bind_ip: Option<String>,
    /// Extra publishes (RCON, REST, aliases) as `host:container/proto`.
    pub extra_ports: Vec<String>,
    pub mounts: Vec<String>,
    pub env: Vec<(String, String)>,
    pub stop_grace: u64,
}

/// The panel's own uid/gid: game containers must write the bind mounts as
/// the same user the panel runs as, or the panel cannot edit them. Root is
/// the one value that may never pass through: psp's init.sh refuses to run
/// the game as PUID/PGID 0 and exits, which with the container restart
/// policy becomes a crash loop — map it to the conventional 1000 pair.
pub(super) fn panel_uid_gid() -> (u32, u32) {
    #[cfg(unix)]
    {
        sanitize_uid_gid(
            nix::unistd::getuid().as_raw(),
            nix::unistd::getgid().as_raw(),
        )
    }
    #[cfg(not(unix))]
    {
        sanitize_uid_gid(1000, 1000)
    }
}

fn sanitize_uid_gid(uid: u32, gid: u32) -> (u32, u32) {
    (
        if uid == 0 { 1000 } else { uid },
        if gid == 0 { 1000 } else { gid },
    )
}

/// `Keep` only means keep once there is something to keep: without an
/// installed manifest the start installs first.
fn effective_update_mode(installed_build_id: Option<&str>, requested: UpdateMode) -> UpdateMode {
    if installed_build_id.is_none() && requested == UpdateMode::Keep {
        UpdateMode::Update
    } else {
        requested
    }
}

/// The `ContainerEnv` for one launch: instance config + panel identity +
/// the one-shot update mode.
pub(super) fn container_env(ctx: &LaunchContext, update: UpdateMode) -> ContainerEnv {
    let (puid, pgid) = panel_uid_gid();
    ContainerEnv {
        puid,
        pgid,
        timezone: ctx.palworld.timezone.clone(),
        game_port: ctx.game_port,
        query_port: ctx.query_port,
        flags: ctx.palworld.flags.clone(),
        enable_ue4ss: ctx.palworld.enable_ue4ss,
        ue4ss_version: ctx.palworld.ue4ss_version.clone(),
        ue4ss_force_update: ctx.palworld.ue4ss_force_update,
        log_filter: ctx.palworld.log_filter,
        log_format: ctx.palworld.log_format.clone(),
        discord_webhook_url: ctx.palworld.discord_webhook_url.clone(),
        update_mode: update,
        steam_username: ctx.palworld.steam_username.clone(),
        steam_password: ctx.palworld.steam_password.clone(),
    }
}

/// Full `docker run` argv for an instance. Detached: the daemon owns the
/// container; the panel reads its logs and talks to the game through
/// `docker exec rest-cli`. The image is the vendored psp-palworld-server
/// build; the instance's `game/` directory is the whole of `/palworld`.
pub(super) fn docker_run_args(
    config: &Config,
    settings: &ServerSettings,
    ctx: &LaunchContext,
    update: UpdateMode,
) -> anyhow::Result<Vec<std::ffi::OsString>> {
    let container = container_name(&ctx.instance_id);
    let image = ctx
        .docker
        .image
        .clone()
        .unwrap_or_else(|| config.docker_image.clone());
    // A never-installed instance has no appmanifest yet; starting it with
    // UPDATE_ON_BOOT=false leaves start.sh without a server binary, the
    // container exits instantly and the restart policy crash-loops it. The
    // first start always installs.
    // A manifest without the server binary (an install that never
    // finished) is not an install either.
    let installed = crate::palworld::version::installed(&ctx.paths.game).build_id;
    let update = effective_update_mode(
        installed
            .as_deref()
            .filter(|_| ctx.paths.server_exe_path().is_file()),
        update,
    );
    let env = container_env(ctx, update);
    // The ini is the source of truth for the REST password/port.
    let ini = tokio_ini_snapshot(&ctx.paths.palworld_settings_path());
    let pairs = env.pairs(&ini.0, &ini.1);
    let mounts = docker::mount_args(
        &ctx.paths,
        config.docker_allow_host_mounts,
        &ctx.docker.extra_mounts,
    )?;
    let spec = RunSpec {
        container: container.clone(),
        image,
        restart: if settings.auto_restart {
            "unless-stopped"
        } else {
            "no"
        },
        memory_mb: ctx.resources.memory_mb,
        cpus: ctx.resources.cpus,
        game_port: ctx.game_port,
        query_port: ctx.query_port,
        bind_ip: ctx.docker.bind_ip.clone(),
        extra_ports: ctx.docker.extra_ports.iter().map(|p| p.spec()).collect(),
        mounts,
        env: pairs.into_iter().collect(),
        stop_grace: stop_grace(settings),
    };
    Ok(run_args(&spec))
}

/// `(WorldSettings, admin_password)` read synchronously from the ini path.
fn tokio_ini_snapshot(
    path: &std::path::Path,
) -> (crate::palworld::settings::WorldSettings, String) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let doc = crate::palworld::settings::WorldSettings::parse(&text);
    let pw = doc.admin_password();
    (doc, pw)
}

/// Render the spec as the `docker run` argv (pure, unit-tested).
pub(super) fn run_args(spec: &RunSpec) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec![
        "docker".into(),
        "run".into(),
        "-d".into(),
        "--name".into(),
        spec.container.clone().into(),
        "--restart".into(),
        spec.restart.into(),
        // Grace period docker's own `stop` gives the container.
        "--stop-timeout".into(),
        spec.stop_grace.to_string().into(),
    ];
    if let Some(mb) = spec.memory_mb {
        args.push("--memory".into());
        args.push(format!("{mb}m").into());
        // Equal swap limit: the container cannot exceed its memory budget by swapping.
        args.push("--memory-swap".into());
        args.push(format!("{mb}m").into());
    }
    if let Some(cpus) = spec.cpus {
        args.push("--cpus".into());
        args.push(format!("{cpus}").into());
    }
    for (k, v) in &spec.env {
        args.push("-e".into());
        args.push(format!("{k}={v}").into());
    }
    // The game and query ports are always published. The REST API and RCON
    // stay inside the container (the panel reaches them through docker
    // exec) unless the instance lists them in `docker.extra_ports`.
    // bind_ip pins the publication to one interface (tailscale/loopback):
    // Docker's DNAT otherwise bypasses host firewalls for 0.0.0.0 binds.
    let prefix = spec
        .bind_ip
        .as_deref()
        .filter(|ip| !ip.trim().is_empty())
        .map(|ip| format!("{}:", ip.trim()))
        .unwrap_or_default();
    args.push("-p".into());
    args.push(format!("{}{}:{}/udp", prefix, spec.game_port, spec.game_port).into());
    if spec.query_port > 0 {
        args.push("-p".into());
        args.push(format!("{}{}:{}/udp", prefix, spec.query_port, spec.query_port).into());
    }
    for extra in &spec.extra_ports {
        args.push("-p".into());
        args.push(format!("{prefix}{extra}").into());
    }
    for mount in &spec.mounts {
        args.push("-v".into());
        args.push(mount.clone().into());
    }
    args.push(spec.image.clone().into());
    args
}

/// Watch one running container via `docker inspect` and report the moment it
/// stops running. The logs reader's exit alone is NOT a reliable exit signal:
/// the daemon can restart the container under its policy, which detaches
/// readers while the container keeps going.
fn spawn_docker_monitor(container: String, exit: oneshot::Sender<String>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut errors = 0u32;
        // The run this monitor watches. A different start time while running
        // means the container was restarted or replaced between two polls
        // (`docker rm -f` + `docker run` takes less than the five misses
        // tolerated below): the attached logs reader and the uptime belong
        // to the old run, so ask for a reattach.
        let mut watched: Option<String> = None;
        loop {
            tokio::time::sleep(Duration::from_millis(750)).await;
            match docker::run_state(&container).await {
                Some(run) if run.status == "running" => {
                    errors = 0;
                    match &watched {
                        None => watched = Some(run.started_at),
                        Some(started) if *started != run.started_at => {
                            let _ = exit.send("reattach needed".into());
                            return;
                        }
                        Some(_) => {}
                    }
                }
                Some(run) => {
                    let _ = exit.send(match run.exit_code {
                        Some(c) => format!("container {} (exit code {c})", run.status),
                        None => format!("container {}", run.status),
                    });
                    return;
                }
                None => {
                    errors += 1;
                    if errors >= 5 {
                        let _ = exit.send("docker unreachable".into());
                        return;
                    }
                }
            }
        }
    })
}

/// The monotonic instant a container run began, from Docker's wall-clock
/// `StartedAt`; now when Docker cannot say.
fn started_instant(started: Option<chrono::DateTime<chrono::Utc>>) -> std::time::Instant {
    let now = std::time::Instant::now();
    started
        .and_then(|t| (chrono::Utc::now() - t).to_std().ok())
        .and_then(|age| now.checked_sub(age))
        .unwrap_or(now)
}

/// Attach console plumbing to an already-running container (fresh start,
/// revive recheck, or adoption after a panel restart).
pub(super) async fn attach_docker(
    config: &Config,
    console: &Console,
    container: &str,
) -> anyhow::Result<Running> {
    let (exit_tx, exit_rx) = oneshot::channel();
    spawn_docker_monitor(container.to_string(), exit_tx);
    let mut running = spawn_logs_reader(
        console,
        container.to_string(),
        docker::logs_argv(container, 400),
        config.console_max_line_bytes,
        exit_rx,
    )
    .await?;
    running.started = started_instant(docker::run_state(container).await.and_then(|r| r.started()));
    Ok(running)
}

/// Attach to the instance's container when it is running; error otherwise.
/// Never starts or creates anything — revival is exclusively the daemon's
/// restart policy's job, so the panel cannot fight a manual `docker stop`.
pub(super) async fn attach_running_container(
    config: &Config,
    console: &Console,
    ctx: &LaunchContext,
) -> anyhow::Result<Running> {
    let container = container_name(&ctx.instance_id);
    match docker::state(&container).await.as_deref() {
        Some("running") => attach_docker(config, console, &container).await,
        _ => anyhow::bail!("container {container} is not running"),
    }
}

#[cfg(test)]
mod docker_args_tests {
    use super::*;

    fn spec() -> RunSpec {
        RunSpec {
            container: "omnipal-test".into(),
            image: "omnipal-palworld:test".into(),
            restart: "unless-stopped",
            memory_mb: Some(16384),
            cpus: Some(4.0),
            game_port: 8211,
            query_port: 27015,
            bind_ip: None,
            extra_ports: vec![],
            mounts: vec!["/data/instances/t/game:/palworld".into()],
            env: vec![
                ("PORT".into(), "8211".into()),
                ("ADMIN_PASSWORD".into(), "secret".into()),
            ],
            stop_grace: 90,
        }
    }

    fn plain(args: &[std::ffi::OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn run_args_carry_policy_limits_ports_mounts_env() {
        let args = plain(&run_args(&spec()));
        assert_eq!(args[0], "docker");
        assert_eq!(args[1], "run");
        assert_eq!(args[2], "-d");
        let name = args.iter().position(|a| a == "--name").unwrap();
        assert_eq!(args[name + 1], "omnipal-test");
        let restart = args.iter().position(|a| a == "--restart").unwrap();
        assert_eq!(args[restart + 1], "unless-stopped");
        let grace = args.iter().position(|a| a == "--stop-timeout").unwrap();
        assert_eq!(args[grace + 1], "90");
        let memory = args.iter().position(|a| a == "--memory").unwrap();
        assert_eq!(args[memory + 1], "16384m");
        let cpus = args.iter().position(|a| a == "--cpus").unwrap();
        assert_eq!(args[cpus + 1], "4");
        assert!(args.contains(&"-p".to_string()));
        assert!(args.contains(&"8211:8211/udp".to_string()));
        assert!(args.contains(&"27015:27015/udp".to_string()));
        // No REST port is ever published.
        assert!(!args.iter().any(|a| a.contains("8212")));
        assert!(args.contains(&"/data/instances/t/game:/palworld".to_string()));
        // One tree: nothing is mounted over a part of /palworld.
        assert_eq!(args.iter().filter(|a| *a == "-v").count(), 1);
        assert!(args.contains(&"PORT=8211".to_string()));
        assert!(args.contains(&"ADMIN_PASSWORD=secret".to_string()));
        // Image is the last argument and nothing follows: the image's own
        // ENTRYPOINT (psp's init.sh) runs untouched.
        assert_eq!(args.last().unwrap(), "omnipal-palworld:test");
        // No --user: psp's init.sh must start as root to usermod steam.
        assert!(!args.iter().any(|a| a == "--user"));
    }

    #[test]
    fn bind_ip_pins_the_publication() {
        let mut s = spec();
        s.bind_ip = Some("100.64.0.5".into());
        let args = plain(&run_args(&s));
        assert!(args.contains(&"100.64.0.5:8211:8211/udp".to_string()));
        assert!(args.contains(&"100.64.0.5:27015:27015/udp".to_string()));
        // Unset means every interface (the old behavior).
        let mut s = spec();
        s.bind_ip = None;
        let args = plain(&run_args(&s));
        assert!(args.contains(&"8211:8211/udp".to_string()));
        assert!(args.contains(&"27015:27015/udp".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("100.64.0.5:")));
    }

    #[test]
    fn extra_ports_are_published_on_the_bind_ip() {
        let mut s = spec();
        s.extra_ports = vec![
            "17992:17992/tcp".into(),
            "17993:17993/tcp".into(),
            "17994:17993/tcp".into(),
        ];
        let args = plain(&run_args(&s));
        for p in ["17992:17992/tcp", "17993:17993/tcp", "17994:17993/tcp"] {
            let at = args.iter().position(|a| a == p).unwrap();
            assert_eq!(args[at - 1], "-p");
        }
        s.bind_ip = Some("100.64.0.5".into());
        let args = plain(&run_args(&s));
        assert!(args.contains(&"100.64.0.5:17994:17993/tcp".to_string()));
        // Still before the image, which stays last.
        assert_eq!(args.last().unwrap(), "omnipal-palworld:test");
    }

    #[test]
    fn limits_and_query_port_are_optional() {
        let mut s = spec();
        s.memory_mb = None;
        s.cpus = None;
        s.query_port = 0;
        let args = plain(&run_args(&s));
        assert!(!args.iter().any(|a| a == "--memory"));
        assert!(!args.iter().any(|a| a == "--cpus"));
        assert!(!args.iter().any(|a| a == "27015:27015/udp"));
        let mut s = spec();
        s.restart = "no";
        let args = plain(&run_args(&s));
        let restart = args.iter().position(|a| a == "--restart").unwrap();
        assert_eq!(args[restart + 1], "no");
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    #[test]
    fn root_panel_maps_to_the_conventional_pair() {
        assert_eq!(sanitize_uid_gid(0, 0), (1000, 1000));
        assert_eq!(sanitize_uid_gid(1000, 1000), (1000, 1000));
        assert_eq!(sanitize_uid_gid(1002, 1003), (1002, 1003));
    }

    #[test]
    fn uptime_counts_from_the_containers_own_start() {
        let started = chrono::Utc::now() - chrono::Duration::minutes(5);
        let age = started_instant(Some(started)).elapsed().as_secs();
        assert!((299..=302).contains(&age), "{age}");
        // Unknown or future start times fall back to now.
        assert!(started_instant(None).elapsed().as_secs() < 1);
        let future = chrono::Utc::now() + chrono::Duration::hours(1);
        assert!(started_instant(Some(future)).elapsed().as_secs() < 1);
    }

    #[test]
    fn first_start_installs_even_when_update_mode_is_keep() {
        use crate::palworld::container_env::UpdateMode;
        assert_eq!(
            effective_update_mode(None, UpdateMode::Keep),
            UpdateMode::Update
        );
        // An explicit user request always passes through.
        assert_eq!(
            effective_update_mode(None, UpdateMode::Beta),
            UpdateMode::Beta
        );
        // Installed builds keep their requested mode.
        assert_eq!(
            effective_update_mode(Some("2394010"), UpdateMode::Keep),
            UpdateMode::Keep
        );
    }
}
