//! Palworld save backups.
//!
//! Two sources feed the Backups page:
//!
//! * **The game's own snapshots** (`bIsUseBackupSaveData`), listed from the
//!   world's `backup/` folder. The panel never writes there; it restores
//!   them in place or exports one as an archive.
//! * **Archives**: `tar.gz` files the panel makes — on demand ("Back up
//!   now": REST save, then the live `Pal/Saved` tree), on the schedule, or
//!   as a safety copy right before a restore replaces anything. They can
//!   also carry the panel's whitelist/bans and the mod trees.
//!
//! Archives hold the same `Saved/` tree as psp's own `backup.sh`
//! (`tar … "Saved/"`, excluding the game's rolling `backup/` folders), so
//! one made by either side restores with the other.

mod archive;
mod hooks;
mod native;
mod restore;
mod schedule;
mod service;
mod settings;
mod types;

pub use service::Backups;
pub use types::{BackupRequest, Hook, Hooks, NativeExportRequest, RestoreOptions};
