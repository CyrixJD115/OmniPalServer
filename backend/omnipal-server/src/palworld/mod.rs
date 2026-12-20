//! The Palworld domain: everything specific to running a Palworld dedicated
//! server inside the psp-palworld-server container.
//!
//! - settings: `PalWorldSettings.ini` (world settings) parse/validate/write
//! - engine: `Engine.ini` (tick rate / netcode tuning)
//! - [`flags`]: server launch arguments
//! - [`rest`]: the game REST API via the container's own `rest-cli`
//! - [`ue4ss`]: UE4SS script mods and logic mods (`.pak`), archive installs
//! - [`native_mods`]: native / proxy-DLL mods living in `Win64`
//! - [`paldefender`]: the PalDefender anti-cheat mod — its files, REST API
//!   tokens/config, `Config.json`, Pal templates and summons
//! - [`saves`]: save worlds under `Pal/Saved/SaveGames/`
//! - [`worlds`]: friendly world names, per-world settings, switching worlds
//! - [`whitelist`]: panel-side whitelist enforcement (kick on join)
//! - [`version`]: installed/latest server build facts
//! - [`container_env`]: the environment contract with the game image

pub mod bans;
pub mod container_env;
pub mod engine;
pub mod flags;
pub mod gvas;
pub mod native_mods;
pub mod paldefender;
pub mod rest;
pub mod saves;
pub mod settings;
pub mod steam_dd;
pub mod steam_update;
pub mod ue4ss;
pub mod ueini;
pub mod version;
pub mod whitelist;
pub mod world;
pub mod worlds;
