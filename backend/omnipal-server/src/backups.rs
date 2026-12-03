//! Palworld save backups: `tar.gz` archives of the instance's `Pal/Saved`
//! tree (config + every world), with trash, verification, restore, pre/post
//! hooks, and scheduled automatic runs — mirroring psp's own `backup.sh`
//! (`tar … "Saved/"`, excluding the game's rolling `backup/` folders) but
//! driven and retained by the panel.

mod archive;
mod hooks;
mod schedule;
mod service;
mod settings;
mod types;

pub use service::Backups;
pub use types::{BackupRequest, Hook, Hooks};
