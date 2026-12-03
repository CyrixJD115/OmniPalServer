//! Control messages between the manager and the supervisor event loop.
//!
//! Palworld's dedicated server console accepts no stdin commands, so there
//! is no command sink: in-game actions (announce, save, shutdown, kick) go
//! through the game REST API ([`crate::palworld::rest::RestClient`]), and
//! process control goes through `docker`.

use super::types::ServerSettings;
use tokio::sync::oneshot;

pub(super) type Reply = oneshot::Sender<anyhow::Result<String>>;

pub(super) enum Control {
    /// start | stop | kill | restart
    Action(String, Reply),
    Settings(ServerSettings, Reply),
    /// Attach to a container that is already running (panel restart).
    Adopt(Reply),
    Shutdown(Reply),
}
