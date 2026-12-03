//! Backup request payloads and pre/post hook configuration types.

use omnipal_core::error::{ApiError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
