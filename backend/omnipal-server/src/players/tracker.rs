//! Player history: a persistent join/leave ledger fed by the game REST API
//! (`GET /players`), polled every few seconds while the container runs.
//! Palworld's console prints no join/leave lines the panel could parse, so
//! the REST poll is the single source of truth — the same data psp's own
//! `player_logging.sh` uses (which the panel disables to avoid duplicates).

use crate::palworld::rest::OnlinePlayer;
use crate::server::{Console, Status};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Poll cadence of the online list while running.
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);
const SAVE_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PlayerRecord {
    /// Display name at last sighting.
    pub name: String,
    /// Stable join identity (`steam_…`, `gdk_…`, `ps5_…`); the ledger key.
    #[serde(default)]
    pub user_id: Option<String>,
    /// Character UID inside the save.
    #[serde(default)]
    pub player_id: Option<String>,
    #[serde(default)]
    pub account_name: Option<String>,
    #[serde(default)]
    pub level: Option<u32>,
    #[serde(default)]
    pub last_ip: Option<String>,
    pub first_seen: i64,
    pub last_seen: i64,
    #[serde(default)]
    pub sessions: u64,
    #[serde(default)]
    pub playtime_secs: u64,
    /// Unix time the current session started; `None` while offline.
    #[serde(default)]
    pub online_since: Option<i64>,
}

#[derive(Default)]
struct State {
    records: BTreeMap<String, PlayerRecord>,
    dirty: bool,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Ledger key: the userId when known, else the name.
pub fn key_of(user_id: &str, name: &str) -> String {
    if user_id.is_empty() || user_id.eq_ignore_ascii_case("None") {
        format!("name:{}", name.trim().to_lowercase())
    } else {
        format!("id:{user_id}")
    }
}

#[derive(Clone)]
pub struct Players {
    state: Arc<Mutex<State>>,
    path: PathBuf,
}

impl Players {
    /// Load `<state_dir>/players.json` (sessions left open by a previous panel
    /// run are closed at their last-seen time) and start the REST poller.
    pub fn spawn(
        console: Console,
        state_dir: &Path,
        token: CancellationToken,
        rest: crate::palworld::rest::RestClient,
        status: watch::Receiver<crate::server::Snapshot>,
    ) -> Self {
        let path = state_dir.join("players.json");
        let mut state = State::default();
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(list) = serde_json::from_slice::<Vec<PlayerRecord>>(&bytes)
        {
            for mut r in list {
                if let Some(since) = r.online_since.take() {
                    r.playtime_secs += (r.last_seen - since).max(0) as u64;
                }
                let key = r
                    .user_id
                    .clone()
                    .map(|u| key_of(&u, &r.name))
                    .unwrap_or_else(|| key_of("", &r.name));
                state.records.insert(key, r);
            }
            state.dirty = true;
        }
        let players = Self {
            state: Arc::new(Mutex::new(state)),
            path,
        };
        tokio::spawn(players.clone().follow(console, rest, status, token));
        players
    }

    async fn follow(
        self,
        console: Console,
        rest: crate::palworld::rest::RestClient,
        mut status: watch::Receiver<crate::server::Snapshot>,
        token: CancellationToken,
    ) {
        let mut poll = tokio::time::interval(POLL_INTERVAL);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut save = tokio::time::interval(SAVE_EVERY);
        let mut was_running = false;
        loop {
            tokio::select! {
                _ = token.cancelled() => break,
                _ = save.tick() => { self.save().await; },
                _ = poll.tick() => {
                    let running = status.borrow_and_update().status == Status::Running;
                    if !running {
                        if was_running {
                            // The server went down: everyone is offline.
                            self.all_offline(now());
                            console.publish_note("[LOCAL] Server stopped; all players marked offline.".into()).await;
                        }
                        was_running = false;
                        continue;
                    }
                    was_running = true;
                    match rest.players().await {
                        Ok(players) => {
                            let (joined, left) = self.reconcile(&players, now());
                            for p in joined {
                                console.publish_note(format!("[LOCAL] {} has joined ({})", p.0, p.1)).await;
                            }
                            for p in left {
                                console.publish_note(format!("[LOCAL] {p} has left")).await;
                            }
                        }
                        Err(e) => {
                            // Booting, REST disabled, or exec hiccup: keep the
                            // last known state; the next poll retries.
                            tracing::debug!(%e, "player poll failed");
                        }
                    }
                },
            }
        }
        self.save().await;
    }

    async fn save(&self) {
        let bytes = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !s.dirty {
                return;
            }
            s.dirty = false;
            serde_json::to_vec_pretty(&s.records.values().collect::<Vec<_>>()).unwrap_or_default()
        };
        if let Err(e) = omnipal_core::files::atomic_write(&self.path, &bytes).await {
            tracing::warn!(%e, path = %self.path.display(), "saving player history failed");
        }
    }

    pub fn list(&self) -> Vec<PlayerRecord> {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<PlayerRecord> = s.records.values().cloned().collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.last_seen));
        out
    }

    pub fn find(&self, key: &str) -> Option<PlayerRecord> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .records
            .get(key)
            .cloned()
    }

    /// Panel rows supply stable record keys, while scripts can supply a
    /// raw platform ID or an unambiguous display name.
    pub fn resolve_target(
        &self,
        target: &str,
        explicit_id: Option<&str>,
    ) -> anyhow::Result<Option<PlayerRecord>> {
        if let Some(id) = explicit_id {
            return Ok(self.find(&key_of(id, "")));
        }
        if let Some(record) = self.find(target).or_else(|| self.find(&key_of(target, ""))) {
            return Ok(Some(record));
        }
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut matches = state
            .records
            .values()
            .filter(|r| r.name.eq_ignore_ascii_case(target));
        let record = matches.next();
        anyhow::ensure!(
            matches.next().is_none(),
            "Several players share this name. Supply a userId."
        );
        Ok(record.cloned())
    }

    /// Make the online set exactly `players`. Returns (joined, left) names
    /// for the console feed.
    pub fn reconcile(
        &self,
        players: &[OnlinePlayer],
        t: i64,
    ) -> (Vec<(String, String)>, Vec<String>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut joined = Vec::new();
        let mut left = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for p in players {
            if p.is_loading() {
                continue;
            }
            let key = key_of(&p.user_id, &p.name);
            seen.push(key.clone());
            let rec = s
                .records
                .entry(key.clone())
                .or_insert_with(|| PlayerRecord {
                    name: p.name.clone(),
                    first_seen: t,
                    ..PlayerRecord::default()
                });
            rec.name = p.name.clone();
            if !p.user_id.is_empty() && !p.user_id.eq_ignore_ascii_case("None") {
                rec.user_id = Some(p.user_id.clone());
            }
            if p.player_id.is_some() {
                rec.player_id = p.player_id.clone();
            }
            if p.account_name.is_some() {
                rec.account_name = p.account_name.clone();
            }
            if p.level.is_some() {
                rec.level = p.level;
            }
            if p.ip.is_some() {
                rec.last_ip = p.ip.clone();
            }
            if rec.online_since.is_none() {
                rec.online_since = Some(t);
                rec.sessions += 1;
                joined.push((p.name.clone(), p.user_id.clone()));
            }
            rec.last_seen = t;
            s.dirty = true;
        }
        let stale: Vec<String> = s
            .records
            .iter()
            .filter(|(k, r)| r.online_since.is_some() && !seen.contains(k))
            .map(|(k, _)| k.clone())
            .collect();
        for k in stale {
            if let Some(rec) = s.records.get_mut(&k)
                && let Some(since) = rec.online_since.take()
            {
                rec.playtime_secs += (t - since).max(0) as u64;
                rec.last_seen = t;
                left.push(rec.name.clone());
                s.dirty = true;
            }
        }
        (joined, left)
    }

    fn all_offline(&self, t: i64) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for rec in s.records.values_mut() {
            if let Some(since) = rec.online_since.take() {
                rec.playtime_secs += (t - since).max(0) as u64;
                rec.last_seen = t;
                changed = true;
            }
        }
        s.dirty |= changed;
    }

    /// Forget a player's history. Returns whether a record existed.
    pub fn forget(&self, key: &str) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let removed = s.records.remove(key).is_some();
        s.dirty |= removed;
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palworld::rest::OnlinePlayer;

    fn player(name: &str, user_id: &str) -> OnlinePlayer {
        OnlinePlayer {
            name: name.into(),
            account_name: None,
            player_id: Some("A".repeat(32)),
            user_id: user_id.into(),
            ip: Some("127.0.0.1".into()),
            ping: Some(12.0),
            level: Some(3),
        }
    }

    fn players() -> Players {
        Players {
            state: Arc::new(Mutex::new(State::default())),
            path: std::env::temp_dir().join(format!("players-{}.json", uuid::Uuid::new_v4())),
        }
    }

    #[test]
    fn player_actions_prefer_ids_and_reject_ambiguous_names() {
        let p = players();
        p.reconcile(&[player("Pal", "steam_1"), player("PAL", "gdk_2")], 1000);
        assert!(p.resolve_target("pal", None).is_err());
        for (target, id) in [("id:gdk_2", None), ("gdk_2", None), ("Pal", Some("gdk_2"))] {
            assert_eq!(
                p.resolve_target(target, id)
                    .unwrap()
                    .unwrap()
                    .user_id
                    .as_deref(),
                Some("gdk_2")
            );
        }
        assert!(p.resolve_target("Pal", Some("steam_3")).unwrap().is_none());
    }

    #[test]
    fn reconcile_tracks_join_leave_and_playtime() {
        let p = players();
        let (joined, left) = p.reconcile(&[player("Pal", "steam_1")], 1_000);
        assert_eq!(joined.len(), 1);
        assert!(left.is_empty());
        let rec = p.find(&key_of("steam_1", "Pal")).unwrap();
        assert!(rec.online_since.is_some());
        assert_eq!(rec.sessions, 1);
        assert_eq!(rec.level, Some(3));
        // Same player again: no duplicate join.
        let (joined, _) = p.reconcile(&[player("Pal", "steam_1")], 1_060);
        assert!(joined.is_empty());
        // Left after 120 s of playtime.
        let (_, left) = p.reconcile(&[], 1_120);
        assert_eq!(left, ["Pal"]);
        let rec = p.find(&key_of("steam_1", "Pal")).unwrap();
        assert!(rec.online_since.is_none());
        assert_eq!(rec.playtime_secs, 120);
        // Loading players are ignored until their ids resolve.
        let mut loading = player("New", "None");
        loading.player_id = Some("0".repeat(32));
        let (joined, _) = p.reconcile(&[loading], 2_000);
        assert!(joined.is_empty());
    }

    #[test]
    fn offline_and_forget() {
        let p = players();
        p.reconcile(&[player("A", "steam_1"), player("B", "steam_2")], 10);
        p.all_offline(70);
        assert!(p.list().iter().all(|r| r.online_since.is_none()));
        assert_eq!(p.list()[0].playtime_secs, 60);
        assert!(p.forget(&key_of("steam_1", "A")));
        assert!(!p.forget(&key_of("steam_1", "A")));
        assert_eq!(p.list().len(), 1);
    }

    #[test]
    fn keys_prefer_the_user_id() {
        assert_eq!(key_of("steam_5", "X"), "id:steam_5");
        assert_eq!(key_of("None", "Pal"), "name:pal");
        assert_eq!(key_of("", "Pal"), "name:pal");
    }
}
