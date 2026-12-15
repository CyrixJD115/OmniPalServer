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
    /// A restart (or update) is in flight: the old container is being
    /// stopped and a new one launched. It stays `Restarting` until the new
    /// process answers the readiness probe — the state is honest about a
    /// restart that is still on its way, instead of reporting success the
    /// moment the request was accepted.
    Restarting,
    /// The game container is down while SteamCMD brings the game files up
    /// to date (a one-off job container); a launch follows.
    Updating,
    Stopping,
    Crashed,
}

impl Status {
    /// The wire name (also what the UI and API messages call it).
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Stopped => "stopped",
            Status::Starting => "starting",
            Status::Running => "running",
            Status::Restarting => "restarting",
            Status::Updating => "updating",
            Status::Stopping => "stopping",
            Status::Crashed => "crashed",
        }
    }
    /// The container is up but the world is not confirmed ready yet.
    pub fn is_booting(self) -> bool {
        matches!(self, Status::Starting | Status::Restarting)
    }
    /// The instance holds its host ports right now.
    pub fn is_live(self) -> bool {
        !matches!(self, Status::Stopped | Status::Crashed)
    }
}

/// One lifecycle action (start / restart / stop …) as the API reports it, so
/// automation can tell an accepted restart from one that actually completed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionState {
    pub id: String,
    /// start | stop | kill | restart | update
    pub kind: String,
    /// running | done | failed
    pub state: String,
    /// Unix seconds.
    pub requested_at: f64,
    pub finished_at: Option<f64>,
    /// Human-readable outcome (set when done or failed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl ActionState {
    pub fn new(kind: &str) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string()[..12].to_owned(),
            kind: kind.to_owned(),
            state: "running".into(),
            requested_at: now_unix(),
            finished_at: None,
            message: None,
        }
    }
    pub fn finish(&mut self, state: &str, message: impl Into<String>) {
        self.state = state.to_owned();
        self.finished_at = Some(now_unix());
        self.message = Some(message.into());
    }
    pub fn is_running(&self) -> bool {
        self.state == "running"
    }
}

pub fn now_unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Live state of the scheduled restart, for the UI and the API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestartStatus {
    /// RFC 3339; `None` while the schedule is off or the zone is invalid.
    pub next_run: Option<String>,
    pub last_run: Option<String>,
    pub last_result: Option<String>,
    /// The scheduled time arrived while another operation (backup, restore)
    /// held the instance; the restart is retried shortly.
    pub deferred: bool,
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
    /// The most recent lifecycle action and how it ended.
    pub action: Option<ActionState>,
    pub restart: RestartStatus,
    /// The last game-build update run (any trigger), if one ever ran.
    pub update: Option<crate::palworld::steam_update::UpdateReport>,
    #[serde(skip)]
    pub started_at: Option<Instant>,
}

/// How the panel keeps the game build current. The panel runs SteamCMD
/// itself (see `palworld::steam_update`); psp's own `UPDATE_ON_BOOT` and
/// `AUTO_UPDATE_*` stay off because they delete the installed manifest
/// before downloading and restart the game from inside the container.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePolicy {
    /// Before every start or restart, compare the installed build with the
    /// latest public one and update first when it is behind.
    pub on_start: bool,
    /// While the server runs, check for a new build every `check_minutes`
    /// and update as soon as nobody is online.
    pub auto: bool,
    /// 10..=1440.
    pub check_minutes: u64,
}

impl Default for UpdatePolicy {
    fn default() -> Self {
        Self {
            on_start: true,
            auto: false,
            check_minutes: 30,
        }
    }
}

impl UpdatePolicy {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (10..=1440).contains(&self.check_minutes),
            "update check interval must be 10..1440 minutes"
        );
        Ok(())
    }
}

/// When a scheduled restart fires: every `every_minutes`, counted in
/// wall-clock time of `timezone` from the first `at` (local time of day).
///
/// "Every 6 hours starting from 2 PM" is `every_minutes: 360, at: "14:00"`:
/// 14:00, 20:00, 02:00, 08:00 in that zone. Wall-clock arithmetic keeps
/// 2 PM meaning 2 PM across daylight-saving changes (one interval is then an
/// hour shorter or longer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RestartSchedule {
    pub enabled: bool,
    /// Minutes between restarts (15..=43200).
    pub every_minutes: u64,
    /// Local time of day of the first restart, 24-hour `HH:MM`.
    pub at: String,
    /// IANA zone `at` is expressed in (the setter's browser zone).
    pub timezone: String,
    /// How long before the restart the first in-game warning goes out
    /// (0..=120; 0 disables warnings). Further warnings follow at 5 and 1
    /// minute when they fall inside this window.
    pub warn_minutes: u64,
    /// Announcement text; `{m}` is replaced with the minutes remaining.
    pub message: String,
}

impl Default for RestartSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            every_minutes: 360,
            at: "04:00".into(),
            timezone: "UTC".into(),
            warn_minutes: 10,
            message: "The server restarts in {m} minute(s). Please save your \
                      progress!"
                .into(),
        }
    }
}

impl RestartSchedule {
    pub const MAX_INTERVAL_MINUTES: u64 = 43_200;
    pub const MAX_WARN_MINUTES: u64 = 120;

    /// Structural validation. The zone is checked here too so a bad name is
    /// refused at save time, not silently at the first tick.
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (15..=Self::MAX_INTERVAL_MINUTES).contains(&self.every_minutes),
            "restart interval must be 15..{} minutes",
            Self::MAX_INTERVAL_MINUTES
        );
        anyhow::ensure!(
            super::schedule::parse_time_of_day(&self.at).is_some(),
            "restart time must be 24-hour HH:MM"
        );
        anyhow::ensure!(
            self.timezone.parse::<chrono_tz::Tz>().is_ok(),
            "restart time zone must be an IANA name such as America/New_York"
        );
        anyhow::ensure!(
            self.warn_minutes <= Self::MAX_WARN_MINUTES,
            "restart warning must be 0..{} minutes",
            Self::MAX_WARN_MINUTES
        );
        anyhow::ensure!(
            self.warn_minutes < self.every_minutes,
            "the restart warning must be shorter than the restart interval"
        );
        anyhow::ensure!(
            !self.message.is_empty()
                && self.message.chars().count() <= 200
                && !self.message.contains(['\n', '\r', '"', '\\']),
            "restart message must be one line of at most 200 characters without quotes"
        );
        Ok(())
    }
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
    /// Palworld's REST API starts answering BEFORE the world finished
    /// loading, so a single answer is not proof the server is up. The
    /// instance counts as running only once the API has kept answering for
    /// this long (0..=600 s).
    pub ready_settle_seconds: u64,
    pub restart_schedule: RestartSchedule,
    pub updates: UpdatePolicy,
}
impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            auto_restart: true,
            auto_restart_delay: 10,
            max_crashes: 3,
            stop_timeout: 60,
            kill_timeout: 30,
            ready_settle_seconds: 30,
            restart_schedule: RestartSchedule::default(),
            updates: UpdatePolicy::default(),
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
            || self.ready_settle_seconds > 600
        {
            anyhow::bail!("invalid grace period or restart delay");
        }
        self.restart_schedule.validate()?;
        self.updates.validate()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_saved_before_the_new_fields_still_load() {
        let old: ServerSettings =
            serde_yaml::from_str("auto_restart: false\nstop_timeout: 90\n").unwrap();
        assert!(!old.auto_restart);
        assert_eq!(old.stop_timeout, 90);
        assert_eq!(old.ready_settle_seconds, 30);
        assert!(!old.restart_schedule.enabled);
        // Settings from before game updates existed update on start.
        assert!(old.updates.on_start && !old.updates.auto);
        assert!(old.validate().is_ok());
        // And a partial nested object falls back field by field.
        let patched: ServerSettings =
            serde_yaml::from_str("restart_schedule:\n  enabled: true\n  timezone: Europe/Berlin\n")
                .unwrap();
        assert_eq!(patched.restart_schedule.timezone, "Europe/Berlin");
        assert_eq!(patched.restart_schedule.every_minutes, 360);
    }

    #[test]
    fn restart_schedule_is_validated() {
        assert!(RestartSchedule::default().validate().is_ok());
        let mut s = RestartSchedule {
            every_minutes: 10,
            ..RestartSchedule::default()
        };
        assert!(s.validate().is_err(), "interval below 15 minutes");
        s.every_minutes = 30;
        s.warn_minutes = 30;
        assert!(
            s.validate().is_err(),
            "warning must be shorter than the interval"
        );
        s.warn_minutes = 5;
        s.at = "2 PM".into();
        assert!(s.validate().is_err(), "time must be 24-hour HH:MM");
        s.at = "14:00".into();
        s.timezone = "Mars/Olympus".into();
        assert!(s.validate().is_err(), "unknown zone");
        s.timezone = "America/New_York".into();
        s.message = "say \"hi\"".into();
        assert!(
            s.validate().is_err(),
            "quotes would break the announce payload"
        );
        s.message = "Restarting in {m} minutes".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn status_wire_names_are_lowercase() {
        assert_eq!(
            serde_json::to_value(Status::Restarting).unwrap(),
            "restarting"
        );
        assert!(Status::Restarting.is_booting() && Status::Restarting.is_live());
        assert!(Status::Starting.is_booting());
        assert!(!Status::Running.is_booting() && Status::Running.is_live());
        assert!(!Status::Stopped.is_live() && !Status::Stopped.is_booting());
    }

    #[test]
    fn actions_start_running_and_end_with_a_timestamp() {
        let mut action = ActionState::new("restart");
        assert!(action.is_running());
        assert_eq!(action.state, "running");
        assert_eq!(action.id.len(), 12);
        action.finish("done", "world ready");
        assert!(!action.is_running());
        assert!(action.finished_at.is_some());
        let wire = serde_json::to_value(&action).unwrap();
        assert_eq!(wire["state"], "done");
        assert_eq!(wire["message"], "world ready");
    }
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
    /// Paths of this instance (game/, backups/, …).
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
