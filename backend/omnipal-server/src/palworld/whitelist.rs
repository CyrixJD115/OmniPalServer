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
        self.entries.iter().any(|e| {
            e.userid
                .as_deref()
                .is_some_and(|u| !u.is_empty() && u == userid)
                || e.name
                    .as_deref()
                    .is_some_and(|n| !n.is_empty() && n.eq_ignore_ascii_case(name))
        })
    }

    /// Add (or update) an entry. Returns true when the list changed.
    pub fn add(&mut self, userid: Option<String>, name: Option<String>, by: &str) -> bool {
        let dup = self.entries.iter().any(|e| {
            (userid.is_some() && e.userid == userid)
                || (name.is_some()
                    && e.name
                        .as_ref()
                        .is_some_and(|n| name.as_ref().is_some_and(|m| n.eq_ignore_ascii_case(m)))
                    || (name.is_none() && userid.is_none()))
        });
        if dup {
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

    /// Remove by userid or name (either matches). Returns the removed count.
    pub fn remove(&mut self, userid: Option<&str>, name: Option<&str>) -> usize {
        let before = self.entries.len();
        self.entries.retain(|e| {
            let matches_user = userid.is_some_and(|u| e.userid.as_deref() == Some(u));
            let matches_name =
                name.is_some_and(|n| e.name.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(n)));
            !(matches_user || matches_name)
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
    fn allowed_matches_userid_and_name_case_insensitively() {
        let mut list = Whitelist::default();
        list.entries.push(entry(Some("steam_123"), Some("Pal")));
        assert!(list.allowed("steam_123", "Anyone"));
        assert!(list.allowed("steam_999", "PAL"));
        assert!(!list.allowed("steam_999", "Other"));
        assert!(!list.allowed("", "someone else"));
    }

    #[test]
    fn add_is_idempotent_and_remove_matches_either_half() {
        let mut list = Whitelist::default();
        assert!(list.add(Some("steam_123".into()), None, "Admin"));
        assert!(!list.add(Some("steam_123".into()), None, "Admin"));
        assert!(list.add(None, Some("Alice".into()), "Admin"));
        assert!(!list.add(Some("steam_999".into()), Some("alice".into()), "Admin"));
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.remove(Some("steam_123"), None), 1);
        assert_eq!(list.remove(None, Some("ALICE")), 1);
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
