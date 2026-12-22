//! API v1 compatibility layer. Services own container, auth, backup and filesystem logic.

mod audit;
mod backups;
mod dispatch;
mod dispatch_authenticated;
mod docs;
mod explorer;
mod helpers;
mod instances;
mod middleware;
mod mods;
mod paldefender;
mod pd_commands;
mod players;
mod rest;
mod router;
mod routes_list;
mod saves;
mod settings;
mod state;
mod steam;
mod whitelist;
mod worldsettings;

pub use router::router;
pub use state::AppState;
