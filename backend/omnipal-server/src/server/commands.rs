//! Control messages between the manager and the supervisor event loop.
//!
//! Palworld's dedicated server console accepts no stdin commands, so there
//! is no command sink: in-game actions (announce, save, shutdown, kick) go
//! through the game REST API ([`crate::palworld::rest::RestClient`]), and
//! process control goes through `docker`.

use super::types::ServerSettings;
use tokio::sync::oneshot;

pub(super) type Reply = oneshot::Sender<anyhow::Result<String>>;

/// What the supervisor reports for a lifecycle action: the legacy message
/// plus what a caller needs to follow the action to its end. A restart is
/// accepted long before the new server is up, so `state` is `running` until
/// the readiness probe closes the action (see `Snapshot::action`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionReceipt {
    pub message: String,
    pub id: Option<String>,
    /// running | done | failed
    pub state: String,
    /// Players online when the request was accepted (`None` if unknown).
    pub players_online: Option<u32>,
}

pub(super) type ActionReply = oneshot::Sender<anyhow::Result<ActionReceipt>>;

pub(super) enum Control {
    /// start | stop | kill | restart | update
    Action(String, ActionReply),
    Settings(ServerSettings, Reply),
    /// Attach to a container that is already running (panel restart).
    Adopt(Reply),
    Shutdown(Reply),
}
