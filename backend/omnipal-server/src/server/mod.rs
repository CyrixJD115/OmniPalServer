//! The supervisor exclusively owns the instance's game container. Readers
//! only mutate bounded console state; no docker CLI call blocks a Tokio
//! worker thread.
//!
//! Split by responsibility:
//! - `types`: shared supervisor data types (status, snapshot, settings,
//!   console events, paths, launch context)
//! - `helpers`: timestamps and console log-level detection
//! - `console`: the bounded console ring with stats and disk journal
//! - `pipes`: container output line splitting
//! - `commands`: control messages (no stdin — Palworld ignores it)
//! - `runtime`: the running-container handle, drain, exit watch, stop ladder
//! - `spawn`: spawning the `docker logs -f` reader and wiring stdio
//! - `docker`: docker run argv, container monitor, container attach
//! - `launch`: seeding config files, image build, container (re)creation
//! - `update`: game-build updates (SteamCMD job, start-time freshness check)
//! - `schedule`: time math for the scheduled restart (pure, unit-tested)
//! - `manager`: the public `ServerManager` handle
//! - `supervisor`: the event loop owning the running instance

mod commands;
mod console;
mod docker;
mod helpers;
mod launch;
mod manager;
mod pipes;
mod runtime;
mod schedule;
mod spawn;
mod supervisor;
mod types;
mod update;

pub use commands::ActionReceipt;
pub use console::{Console, Replay};
pub use helpers::{detect_level, now};
pub use launch::generated_admin_password;
pub use manager::ServerManager;
pub use types::{
    ActionState, ConsoleEvent, ErrorStat, GlobalLaunch, LaunchContext, RestartSchedule,
    RestartStatus, ServerPaths, ServerSettings, Snapshot, Status, UpdatePolicy,
};
pub use update::{
    ABORTED, DdLogin, LiveJob, LoginChoice, SessionInfo, SteamSignIn, UpdateRequest,
    login_cache_dir, session_info, session_store,
};
