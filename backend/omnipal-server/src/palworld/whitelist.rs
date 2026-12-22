//! Server whitelist. Palworld has NO native whitelist — the only built-in
//! access controls are the join password and ban lists. The community
//! pattern (kick-on-join bots over the REST API) is implemented here: the
//! panel polls the online player list every few seconds and kicks anyone
//! who is neither whitelisted by `userId` nor by name. There is an
//! unavoidable window between join and kick; document it, don't hide it.
//!
//! The list persists per instance in `whitelist.yaml` so it survives
//! container rebuilds. For a hardened, in-server alternative see
//! PalDefender (`Pal/Binaries/Win64/PalDefender/WhiteList.json` +
//! `useWhitelist` in its `Config.json`) — editable through the Files page
//! when installed.

use omnipal_core::files::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const SAVE_EVERY: Duration = std::time::Duration::from_secs(5);
/// Poll cadence for the enforcement loop while enabled.
pub const POLL_INTERVAL: Duration = std::time::Duration::from_secs(3);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WhitelistEntry {
    /// Palworld join identity (`steam_<17 digits>`); optional when only the
    /// name is known. Names are matched case-insensitively but can be
    /// spoofed — add the userId once the player has joined once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub userid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub added_at: String,
    #[serde(default)]
    pub added_by: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Whitelist {
    pub enabled: bool,
    /// The in-game kick message (one line, no quotes).
    pub message: String,
    pub entries: Vec<WhitelistEntry>,
}

impl Default for Whitelist {
    fn default() -> Self {
        Self {
            enabled: false,
            message: "You are not on this server's whitelist.".into(),
            entries: Vec::new(),
        }
    }
}

impl Whitelist {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_yaml::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub async fn save(&self, path: &Path) -> anyhow::Result<()> {
        let text = serde_yaml::to_string(self)?;
        atomic_write(path, text.as_bytes()).await
    }

    pub fn allowed(&self, userid: &str, name: &str) -> bool {
        self.entries.iter().any(
            |entry| match entry.userid.as_deref().filter(|id| !id.is_empty()) {
                Some(id) => id == userid,
                None => entry
                    .name
                    .as_deref()
                    .is_some_and(|n| !n.is_empty() && n.eq_ignore_ascii_case(name)),
            },
        )
    }

    /// Binding a previously name-only entry to a known account removes the
    /// name-only grant. Different accounts can share a display name.
    pub fn add(&mut self, userid: Option<String>, name: Option<String>, by: &str) -> bool {
        let same_name = |e: &WhitelistEntry| {
            e.name
                .as_deref()
                .zip(name.as_deref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        if let Some(id) = &userid {
            if self.entries.iter().any(|e| e.userid.as_ref() == Some(id)) {
                return false;
            }
            self.entries.retain(|e| e.userid.is_some() || !same_name(e));
        } else if name.is_none() || self.entries.iter().any(same_name) {
            return false;
        }
        self.entries.push(WhitelistEntry {
            userid,
            name,
            added_at: chrono::Utc::now().to_rfc3339(),
            added_by: by.to_owned(),
        });
        true
    }

    /// Remove exactly the requested identity. A display label must never
    /// remove another account that happens to have the same name.
    pub fn remove(&mut self, userid: Option<&str>, name: Option<&str>) -> usize {
        let before = self.entries.len();
        self.entries.retain(|entry| match userid {
            Some(id) => entry.userid.as_deref() != Some(id),
            None => {
                entry.userid.is_some()
                    || !name.is_some_and(|n| {
                        entry
                            .name
                            .as_deref()
                            .is_some_and(|m| m.eq_ignore_ascii_case(n))
                    })
            }
        });
        before - self.entries.len()
    }
}

/// The enforcement loop: poll `players`, kick anyone not whitelisted. Every
/// outcome is reported through `report` (as console lines). Failures of the
/// REST API are logged and skipped, never crash the loop.
pub fn spawn_enforcer(
    rest: crate::palworld::rest::RestClient,
    whitelist_path: PathBuf,
    token: CancellationToken,
    status: tokio::sync::watch::Receiver<crate::server::Snapshot>,
    report: impl Fn(String) + Send + Sync + 'static,
) {
    tokio::spawn(async move {
        let report = std::sync::Arc::new(report);
        let mut status = status;
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = token.cancelled() => break,
                _ = interval.tick() => {}
            }
            // Each poll is a `docker exec`; skip it entirely while the
            // container is not running (nothing to enforce, no exec spawn).
            if status.borrow_and_update().status != crate::server::Status::Running {
                continue;
            }
            let list = Whitelist::load(&whitelist_path);
            if !list.enabled {
                continue;
            }
            let players = match rest.players().await {
                Ok(p) => p,
                // Server not up / REST disabled: nothing to enforce.
                Err(_) => continue,
            };
            for player in players {
                if player.is_loading() {
                    // Both ids are placeholders mid-load; kick/ban cannot
                    // target them yet — the next poll catches them.
                    continue;
                }
                if list.allowed(&player.user_id, &player.name) {
                    continue;
                }
                let who = if player.name.is_empty() {
                    player.user_id.clone()
                } else {
                    player.name.clone()
                };
                match rest.kick(&player.user_id, &list.message).await {
                    Ok(()) => report(format!(
                        "[LOCAL] Whitelist: kicked {who} ({}) — not whitelisted",
                        player.user_id
                    )),
                    Err(e) => report(format!("[LOCAL] Whitelist: failed to kick {who}: {e}")),
                }
            }
            let _ = SAVE_EVERY;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(userid: Option<&str>, name: Option<&str>) -> WhitelistEntry {
        WhitelistEntry {
            userid: userid.map(str::to_owned),
            name: name.map(str::to_owned),
            added_at: "now".into(),
            added_by: "test".into(),
        }
    }

    #[test]
    fn named_accounts_require_their_id_and_name_only_entries_still_work() {
        let mut list = Whitelist::default();
        list.entries.push(entry(Some("steam_123"), Some("Pal")));
        assert!(list.allowed("steam_123", "Anyone"));
        assert!(!list.allowed("steam_999", "PAL"));
        list.entries.push(entry(None, Some("Alice")));
        assert!(list.allowed("steam_999", "ALICE"));
        assert!(!list.allowed("steam_999", "Other"));
        assert!(!list.allowed("", "someone else"));
    }

    #[test]
    fn binding_and_removing_one_account_never_affects_a_namesake() {
        let mut list = Whitelist::default();
        assert!(list.add(Some("steam_123".into()), None, "Admin"));
        assert!(!list.add(Some("steam_123".into()), None, "Admin"));
        assert!(list.add(None, Some("Alice".into()), "Admin"));
        assert!(list.add(Some("steam_999".into()), Some("alice".into()), "Admin"));
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.remove(Some("steam_123"), None), 1);
        assert!(!list.allowed("steam_777", "Alice"));
        assert!(list.add(Some("steam_777".into()), Some("Alice".into()), "Admin"));
        assert_eq!(list.remove(None, Some("ALICE")), 0);
        assert_eq!(list.remove(Some("steam_999"), Some("Alice")), 1);
        assert!(list.allowed("steam_777", "Alice"));
        assert!(!list.allowed("steam_999", "Alice"));
        assert!(list.add(None, Some("Bob".into()), "Admin"));
        assert_eq!(list.remove(None, Some("BOB")), 1);
        assert_eq!(list.remove(Some("x"), None), 0);
    }

    #[test]
    fn yaml_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whitelist.yaml");
        let mut list = Whitelist {
            message: "nope".into(),
            ..Whitelist::default()
        };
        list.add(Some("steam_42".into()), Some("Bob".into()), "Admin");
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async { list.save(&path).await }).unwrap();
        let loaded = Whitelist::load(&path);
        assert_eq!(loaded, list);
        // Missing file → defaults.
        assert_eq!(
            Whitelist::load(&dir.path().join("nope.yaml")),
            Whitelist::default()
        );
    }
}
