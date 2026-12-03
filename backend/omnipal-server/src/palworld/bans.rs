//! The panel's own ban ledger.
//!
//! Palworld applies `/ban`/`unban` (REST `ban`/`unban`) to an internal list
//! that no documented file or API exposes — bans persist across restarts
//! but cannot be listed back from the game. The panel therefore keeps its
//! own ledger (`bans.yaml` per instance) of every ban it performs, so the
//! Players page can show, audit, and undo them.

use omnipal_core::files::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BanEntry {
    /// The Palworld join identity (`steam_…`, `gdk_…`, `ps5_…`).
    pub userid: String,
    /// Name at ban time, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub banned_at: String,
    #[serde(default)]
    pub banned_by: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BanLedger {
    pub entries: Vec<BanEntry>,
}

impl BanLedger {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_yaml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub async fn save(&self, path: &Path) -> anyhow::Result<()> {
        let text = serde_yaml::to_string(self)?;
        atomic_write(path, text.as_bytes()).await
    }

    pub fn is_banned(&self, userid: &str) -> bool {
        self.entries.iter().any(|e| e.userid == userid)
    }

    /// Record a ban (or update the reason/name of an existing one).
    pub fn record(
        &mut self,
        userid: &str,
        name: Option<&str>,
        reason: Option<&str>,
        by: &str,
    ) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.userid == userid) {
            if name.is_some() {
                entry.name = name.map(str::to_owned);
            }
            if reason.is_some() {
                entry.reason = reason.map(str::to_owned);
            }
            return true;
        }
        self.entries.push(BanEntry {
            userid: userid.to_owned(),
            name: name.map(str::to_owned),
            reason: reason.map(str::to_owned),
            banned_at: chrono::Utc::now().to_rfc3339(),
            banned_by: by.to_owned(),
        });
        true
    }

    /// Drop a ban from the ledger (after a successful unban).
    pub fn remove(&mut self, userid: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.userid != userid);
        before != self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_remove_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bans.yaml");
        let mut ledger = BanLedger::default();
        assert!(ledger.record("steam_42", Some("Bob"), Some("griefing"), "Admin"));
        assert!(ledger.is_banned("steam_42"));
        assert!(!ledger.is_banned("steam_43"));
        // Re-recording updates instead of duplicating.
        assert!(ledger.record("steam_42", None, Some("worse"), "Admin"));
        assert_eq!(ledger.entries.len(), 1);
        assert_eq!(ledger.entries[0].reason.as_deref(), Some("worse"));
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async { ledger.save(&path).await }).unwrap();
        let mut loaded = BanLedger::load(&path);
        assert_eq!(loaded, ledger);
        assert!(loaded.remove("steam_42"));
        assert!(!loaded.remove("steam_42"));
        assert_eq!(loaded, BanLedger::default());
    }
}
