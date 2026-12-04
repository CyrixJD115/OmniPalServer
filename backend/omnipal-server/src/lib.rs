//! Palworld domain layer. The supervisor exclusively owns the game
//! container (psp-palworld-server under GE-Proton), its console pipeline,
//! the game REST API client, backups, UE4SS mod management, and the
//! whitelist enforcer.
pub mod backups;
pub mod docker;
pub mod docker_files;
pub mod instances;
mod journal;
pub mod metrics;
pub mod palworld;
pub mod players;
pub mod server;
