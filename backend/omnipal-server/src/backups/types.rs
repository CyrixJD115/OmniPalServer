//! Backup request payloads and pre/post hook configuration types.

use omnipal_core::error::{ApiError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A live export of the instance: the `Pal/Saved` tree plus whichever
/// optional sections are ticked.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupRequest {
    pub tag: String,
    pub prefix: String,
    pub export_folder: String,
    pub compression: String,
    pub dry_run: bool,
    pub run_hooks: bool,
    /// Call the game's REST `save` first when the server runs.
    pub save_first: bool,
    /// Re-read the finished archive (full gzip + tar parse) before reporting
    /// success.
    pub verify: bool,
    /// Archive `Saved/Config` (PalWorldSettings.ini, Engine.ini,
    /// GameUserSettings.ini).
    pub include_configs: bool,
    /// Archive the panel's `whitelist.yaml` and `bans.yaml` under `Panel/`.
    pub include_whitelist_bans: bool,
    /// Archive the UE4SS, logic and native mod trees under `Mods/`.
    pub include_mods: bool,
}
impl Default for BackupRequest {
    fn default() -> Self {
        Self {
            tag: "manual".into(),
            prefix: "manual_backup".into(),
            export_folder: String::new(),
            compression: "deflate".into(),
            dry_run: false,
            run_hooks: true,
            save_first: true,
            verify: true,
            include_configs: true,
            include_whitelist_bans: true,
            include_mods: false,
        }
    }
}

/// Exporting one of the game's own snapshots as a portable archive.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeExportRequest {
    /// `<account>/<world>/backup/<…>` as returned by the native listing.
    pub id: String,
    pub tag: String,
    pub prefix: String,
    pub export_folder: String,
    pub compression: String,
    pub verify: bool,
    pub include_configs: bool,
    pub include_whitelist_bans: bool,
    pub include_mods: bool,
}
impl Default for NativeExportRequest {
    fn default() -> Self {
        Self {
            id: String::new(),
            tag: "native".into(),
            prefix: "native_backup".into(),
            export_folder: String::new(),
            compression: "deflate".into(),
            verify: true,
            include_configs: true,
            include_whitelist_bans: true,
            include_mods: false,
        }
    }
}

/// What a restore may replace besides the save tree.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RestoreOptions {
    /// Start the server once the files are in place.
    pub start_after: bool,
    /// Restore `Panel/` (whitelist, bans) when the archive carries it.
    pub restore_panel: bool,
    /// Restore `Mods/` when the archive carries it.
    pub restore_mods: bool,
}
impl Default for RestoreOptions {
    fn default() -> Self {
        Self {
            start_after: false,
            restore_panel: true,
            restore_mods: true,
        }
    }
}

/// One hook step. `command` runs shell inside the panel container (needs
/// `BACKUP_HOOKS_ENABLED`), `announce` posts an in-game message through the
/// game REST API, `wait`/`comment` are local.
#[derive(Clone, Serialize, Deserialize)]
pub struct Hook {
    pub r#type: String,
    pub value: Value,
}
impl Hook {
    pub(super) fn text(&self) -> String {
        self.value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| self.value.to_string())
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Hooks {
    pub before: Vec<Hook>,
    pub after: Vec<Hook>,
}
impl Hooks {
    pub fn validate(&self) -> Result<()> {
        for h in self.before.iter().chain(&self.after) {
            if !["command", "wait", "comment", "announce"].contains(&h.r#type.as_str()) {
                return Err(ApiError::bad("Invalid hook type"));
            }
            if h.r#type == "wait"
                && !h
                    .value
                    .as_u64()
                    .or_else(|| h.value.as_str()?.parse().ok())
                    .is_some_and(|n| (1..=600).contains(&n))
            {
                return Err(ApiError::bad("wait value must be 1..600 seconds"));
            }
            if ["announce", "command", "comment"].contains(&h.r#type.as_str())
                && !h.value.is_string()
            {
                return Err(ApiError::bad("Hook value must be a string"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn include_flags_default_to_configs_and_whitelist_on_mods_off() {
        let live: BackupRequest = serde_json::from_str("{}").unwrap();
        assert!(live.include_configs);
        assert!(live.include_whitelist_bans);
        assert!(!live.include_mods);
        assert!(live.save_first && live.verify && live.run_hooks);
        assert_eq!(live.prefix, "manual_backup");

        let native: NativeExportRequest = serde_json::from_str(r#"{"id":"x"}"#).unwrap();
        assert!(native.include_configs && native.include_whitelist_bans);
        assert!(!native.include_mods);
        assert_eq!(native.prefix, "native_backup");
        assert_eq!(native.tag, "native");

        let opts: RestoreOptions = serde_json::from_str("{}").unwrap();
        assert!(!opts.start_after);
        assert!(opts.restore_panel && opts.restore_mods);

        let picked: BackupRequest =
            serde_json::from_str(r#"{"include_mods":true,"include_configs":false}"#).unwrap();
        assert!(picked.include_mods);
        assert!(!picked.include_configs);
        assert!(
            picked.include_whitelist_bans,
            "untouched flags keep their defaults"
        );
    }
}
