//! HTTP surface of the panel: REST routes, authenticated WebSocket streams,
//! the JWT user/role store, and the embedded UI.
pub mod api;
pub mod auth;
pub mod bundle;
pub mod server_proc;
pub mod websocket;
