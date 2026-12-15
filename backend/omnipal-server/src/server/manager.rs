//! The public handle around the supervisor: `ServerManager` owns the control
//! channel, the state/settings/launch watch receivers, and the console ring,
//! and is the API the rest of the panel talks to.

use anyhow::{Context, bail};
use omnipal_core::config::Config;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use super::commands::{ActionReceipt, Control};
use super::console::Console;
use super::supervisor::supervise;
use super::types::{LaunchContext, ServerPaths, ServerSettings, Snapshot, Status};
use super::update::{LiveJob, UpdateControl, UpdateRequest};
use crate::instances::container_name;
use crate::palworld::{rest::RestClient, version};

#[derive(Clone)]
pub struct ServerManager {
    control: mpsc::Sender<Control>,
    pub state: watch::Receiver<Snapshot>,
    pub settings: watch::Receiver<ServerSettings>,
    launch: watch::Receiver<LaunchContext>,
    launch_tx: watch::Sender<LaunchContext>,
    pub console: Console,
    shutdown: CancellationToken,
    /// Serializes long operations on this instance (lifecycle actions,
    /// backups, restores). The scheduled restart takes it too, so it never
    /// cuts a backup in half.
    pub operations: Arc<tokio::sync::Mutex<()>>,
    /// Cancels a running game update; carries a one-time Steam Guard code.
    update_control: Arc<UpdateControl>,
}
impl ServerManager {
    #[allow(clippy::too_many_arguments)]
    pub fn with_paths(
        config: Arc<Config>,
        shutdown: CancellationToken,
        paths: ServerPaths,
        launch: LaunchContext,
        console: Console,
    ) -> anyhow::Result<Self> {
        let settings: ServerSettings = match std::fs::read_to_string(&paths.settings_path) {
            Ok(s) => serde_yaml::from_str(&s).context("invalid server settings")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ServerSettings::default(),
            Err(e) => return Err(e.into()),
        };
        settings.validate()?;
        let snapshot = Snapshot {
            status: Status::Stopped,
            pid: None,
            uptime: 0.0,
            build_id: None,
            crash_count: 0,
            auto_restart: settings.auto_restart,
            limits: launch.resources,
            action: None,
            restart: Default::default(),
            update: super::update::load_report(&paths.state_dir),
            started_at: None,
        };
        let (state_tx, state) = watch::channel(snapshot);
        let (settings_tx, settings_rx) = watch::channel(settings);
        let (launch_tx, launch_rx) = watch::channel(launch);
        let (control, control_rx) = mpsc::channel(32);
        let operations: Arc<tokio::sync::Mutex<()>> = Arc::default();
        let update_control: Arc<UpdateControl> = Arc::default();
        let flush_console = console.clone();
        let flush_shutdown = shutdown.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(250));
            loop {
                tokio::select! { _=flush_shutdown.cancelled()=>{let _=flush_console.flush().await; break;}, _=interval.tick()=>{if let Err(e)=flush_console.flush().await {tracing::error!(%e,"console journal flush failed");}} }
            }
        });
        let manager = Self {
            control,
            state,
            settings: settings_rx,
            launch: launch_rx,
            launch_tx: launch_tx.clone(),
            console: console.clone(),
            shutdown: shutdown.clone(),
            operations: operations.clone(),
            update_control: update_control.clone(),
        };
        tokio::spawn(supervise(
            config,
            shutdown,
            paths,
            operations,
            update_control,
            control_rx,
            state_tx,
            settings_tx,
            launch_tx,
            console,
        ));
        Ok(manager)
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut s = self.state.borrow().clone();
        let launch = self.launch.borrow();
        s.limits = launch.resources;
        s.uptime = s
            .started_at
            .filter(|_| s.status == Status::Running)
            .map_or(0.0, |i| i.elapsed().as_secs_f64());
        // Installed build id from the bind-mounted Steam manifest (cheap file
        // read; empty when the server has never been installed).
        s.build_id = version::installed(&launch.paths.game).build_id;
        s
    }
    /// The docker container this instance owns.
    pub fn container(&self) -> String {
        container_name(&self.launch.borrow().instance_id)
    }
    /// Game REST API client for this instance's container.
    pub fn rest(&self) -> RestClient {
        RestClient::new(&self.container())
    }
    pub fn launch(&self) -> LaunchContext {
        self.launch.borrow().clone()
    }
    /// Swap the launch context (ports/resources/palworld config). Applies on
    /// the next start; callers reject changes while the instance runs.
    pub fn set_launch(&self, launch: LaunchContext) {
        self.launch_tx.send_replace(launch);
    }
    /// Run a lifecycle action. A restart (or update) is accepted long before
    /// the new server is up: the receipt carries the action's id and state,
    /// and [`ServerManager::snapshot`] reports the action until it ends.
    pub async fn action(&self, action: &str) -> anyhow::Result<ActionReceipt> {
        // The supervisor is busy for the whole of a game update; a stop
        // must reach the job directly or it would wait behind it.
        if matches!(action, "stop" | "kill") {
            self.cancel_update();
        }
        let (tx, rx) = oneshot::channel();
        self.control
            .send(Control::Action(action.into(), tx))
            .await
            .context("supervisor stopped")?;
        rx.await.context("supervisor stopped")?
    }
    /// Update the game build: stop, download, start. `request` picks the
    /// Steam login (`None`: automatic) and may carry a Steam Guard code.
    pub async fn update(&self, request: Option<UpdateRequest>) -> anyhow::Result<ActionReceipt> {
        if let Some(code) = request.as_ref().and_then(|r| r.guard_code.as_ref()) {
            anyhow::ensure!(
                crate::palworld::steam_update::valid_guard_code(code),
                "a Steam Guard code is five letters or digits"
            );
        }
        anyhow::ensure!(
            !self.update_control.hub.is_running(),
            "a game update is already running"
        );
        self.update_control.set_request(request);
        self.action("update").await
    }
    /// End a running game update for a stop (no-op when none runs).
    pub fn cancel_update(&self) {
        self.update_control.cancel();
    }
    /// End a running game update as failed; the installed build starts.
    pub fn abort_update(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.update_control.hub.is_running(),
            "no game update is running"
        );
        self.update_control.hub.abort();
        Ok(())
    }
    /// Answer the running update's Steam Guard prompt.
    pub fn update_input(&self, code: &str) -> anyhow::Result<()> {
        self.update_control.hub.input(code)
    }
    /// The running (or last) update job as the browser follows it.
    pub fn update_live(&self) -> LiveJob {
        self.update_control.hub.snapshot()
    }
    pub async fn configure(&self, settings: ServerSettings) -> anyhow::Result<String> {
        settings.validate()?;
        let (tx, rx) = oneshot::channel();
        self.control
            .send(Control::Settings(settings, tx))
            .await
            .context("supervisor stopped")?;
        rx.await.context("supervisor stopped")?
    }
    /// Adopt a container that is already active (for example after a panel
    /// restart). No-op when nothing is running.
    pub async fn adopt_if_active(&self) -> anyhow::Result<String> {
        let (tx, rx) = oneshot::channel();
        self.control
            .send(Control::Adopt(tx))
            .await
            .context("supervisor stopped")?;
        rx.await.context("supervisor stopped")?
    }
    pub async fn shutdown(&self) -> anyhow::Result<()> {
        let (tx, rx) = oneshot::channel();
        self.control
            .send(Control::Shutdown(tx))
            .await
            .context("supervisor stopped")?;
        let result = rx.await.context("supervisor stopped")?;
        self.shutdown.cancel();
        result.map(|_| ())
    }
    /// Error when the instance is not in a state where `action` makes sense.
    /// A stop (or kill) is always allowed while anything is up — including
    /// a boot or a restart in flight, which must never be unstoppable.
    pub fn ensure_action_allowed(&self, action: &str) -> anyhow::Result<()> {
        let status = self.snapshot().status;
        match action {
            "start" if status.is_live() => bail!("Server is already running"),
            "stop" | "kill" if !status.is_live() => bail!("Server is not running"),
            "restart" if status != Status::Running => bail!("Server is not running"),
            "update" if !matches!(status, Status::Running | Status::Stopped | Status::Crashed) => {
                bail!("Wait until the server has finished {}", status.as_str())
            }
            _ => Ok(()),
        }
    }
}
