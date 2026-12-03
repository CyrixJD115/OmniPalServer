//! Shared supervisor data types: run status, state snapshots, per-instance
//! settings, console events, error statistics, instance filesystem paths,
//! and the launch context.
//!
//! OmniPal supervises exactly one thing per instance: a psp-palworld-server
//! container. There is no backend choice, no native/systemd deployment, and
//! no TPS — Palworld reports its health over the game REST API instead.

use crate::instances::{DockerConfig, PalworldInstanceConfig, ResourcePolicy};
use omnipal_core::config::Config;
use omnipal_core::paths::InstancePaths;
use serde::{Deserialize, Serialize};
use std::time::Instant;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
}

/// Everything the UI needs about one instance's runtime.
#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub status: Status,
    /// PID of the panel's `docker logs -f` reader — useful for liveness,
    /// NOT the game server process (that lives in the container).
    pub pid: Option<u32>,
    pub uptime: f64,
    /// Palworld build id of the installed files, when the appmanifest is
    /// readable.
    pub build_id: Option<String>,
    pub crash_count: u32,
    pub auto_restart: bool,
    /// Configured limits (container-level).
    pub limits: ResourcePolicy,
    #[serde(skip)]
    pub started_at: Option<Instant>,
}

/// Per-instance supervisor settings, persisted in the instance dir.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerSettings {
    pub auto_restart: bool,
    pub auto_restart_delay: u64,
    pub max_crashes: u32,
    /// Grace period given to the REST shutdown before `docker stop`.
    pub stop_timeout: u64,
    /// Budget for the `docker stop` ladder before `docker kill`.
    pub kill_timeout: u64,
}
impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            auto_restart: true,
            auto_restart_delay: 10,
            max_crashes: 3,
            stop_timeout: 60,
            kill_timeout: 30,
        }
    }
}
impl ServerSettings {
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.auto_restart_delay == 0
            || self.stop_timeout == 0
            || self.kill_timeout == 0
            || self.stop_timeout > 600
            || self.kill_timeout > 600
            || self.auto_restart_delay > 3600
        {
            anyhow::bail!("invalid grace period or restart delay");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsoleEvent {
    pub r#type: String,
    pub sequence: u64,
    pub stream_id: Uuid,
    pub line: String,
    pub level: String,
    pub timestamp: f64,
    pub source: String,
    pub continued: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ErrorStat {
    pub signature: String,
    pub count: u64,
    pub first_seen: f64,
    pub last_seen: f64,
}

/// Per-instance filesystem locations the supervisor persists to.
#[derive(Clone, Debug)]
pub struct ServerPaths {
    pub settings_path: std::path::PathBuf,
    pub state_dir: std::path::PathBuf,
    pub journal_root: std::path::PathBuf,
}

/// How one instance is launched: identity, container options, ports, and
/// the Palworld-specific configuration.
#[derive(Clone, Debug)]
pub struct LaunchContext {
    pub instance_id: String,
    pub instance_name: String,
    pub resources: ResourcePolicy,
    pub game_port: u16,
    pub query_port: u16,
    /// Start the container with the panel.
    pub autostart: bool,
    pub docker: DockerConfig,
    pub palworld: PalworldInstanceConfig,
    /// Paths of this instance (server/, mods/, backups/, …).
    pub paths: InstancePaths,
    /// Panel-level config for docker image / psp build context.
    pub global: GlobalLaunch,
}

/// The panel-level bits a launch needs (kept separate so `LaunchContext`
/// stays cloneable without dragging the whole `Config` along).
#[derive(Clone, Debug)]
pub struct GlobalLaunch {
    pub docker_image: String,
    pub psp_dir: std::path::PathBuf,
}

impl GlobalLaunch {
    pub fn from_config(config: &Config) -> Self {
        Self {
            docker_image: config.docker_image.clone(),
            psp_dir: config.psp_dir.clone(),
        }
    }
}
