//! World integrity checks: catch the "blank world minted over the real one"
//! failure mode loudly instead of reporting a healthy server.
//!
//! Palworld boots whatever `DedicatedServerName=` in GameUserSettings.ini
//! points at. When that folder is missing (or holds only a fresh scaffold),
//! the game mints a brand-new random-GUID world and plays it as day 1 —
//! while the imported or existing save sits untouched next to it. The check
//! compares the configured GUID against what actually exists on disk.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// A `Level.sav` below this size is a fresh scaffold, not a played world.
/// A brand-new world's Level.sav is a few KB; real saves start around 20 KB
/// and grow quickly.
pub(super) const BLANK_SAVE_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldVerdict {
    /// No GameUserSettings.ini yet — nothing ever booted, nothing to check.
    Fresh,
    /// The configured GUID has a save of plausible size.
    Ok,
    /// The configured GUID has no Level.sav at all.
    MissingSave,
    /// A Level.sav exists but is only a blank scaffold.
    BlankSave,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorldCheck {
    pub verdict: WorldVerdict,
    /// GUID the server is configured to boot.
    pub configured_guid: Option<String>,
    /// Size of the configured GUID's Level.sav, when present.
    pub level_sav_bytes: Option<u64>,
    /// Other GUID folders that DO hold substantial saves — the classic
    /// "imported world invisible to the server" signature.
    pub healthy_other_guids: Vec<String>,
}

/// `DedicatedServerName=` out of the instance's GameUserSettings.ini (the
/// game rewrites that file at boot, so callers should re-check after boot).
async fn configured_guid(config_dir: &Path) -> Option<String> {
    let text = tokio::fs::read_to_string(config_dir.join("GameUserSettings.ini"))
        .await
        .ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line
            .strip_prefix("DedicatedServerName=")
            .or_else(|| line.strip_prefix("DedicatedServerName ="))
        {
            let value = value.trim().trim_matches('"');
            if !value.is_empty() && !value.starts_with('#') && value != ";" {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// GUID folders under SaveGames/0 with a Level.sav of plausible size.
async fn healthy_guids(saves_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(saves_dir.join("0")).await else {
        return out;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let sav = entry.path().join("Level.sav");
        if let Ok(meta) = tokio::fs::metadata(&sav).await
            && meta.len() >= BLANK_SAVE_BYTES
        {
            out.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    out.sort();
    out
}

/// Check the world the instance is configured to boot.
pub async fn check(server_dir: &Path) -> WorldCheck {
    let config_dir = server_dir.join("Config").join("WindowsServer");
    let saves_dir = server_dir.join("SaveGames");
    let guid = configured_guid(&config_dir).await;
    let Some(guid) = guid else {
        return WorldCheck {
            verdict: WorldVerdict::Fresh,
            configured_guid: None,
            level_sav_bytes: None,
            healthy_other_guids: healthy_guids(&saves_dir).await,
        };
    };
    let level_sav: PathBuf = saves_dir.join("0").join(&guid).join("Level.sav");
    let size = tokio::fs::metadata(&level_sav).await.map(|m| m.len()).ok();
    let verdict = match size {
        None => WorldVerdict::MissingSave,
        Some(n) if n < BLANK_SAVE_BYTES => WorldVerdict::BlankSave,
        Some(_) => WorldVerdict::Ok,
    };
    let mut others = healthy_guids(&saves_dir).await;
    others.retain(|g| *g != guid);
    WorldCheck {
        verdict,
        configured_guid: Some(guid),
        level_sav_bytes: size,
        healthy_other_guids: others,
    }
}

/// The loud one-line summary for the console; `None` when nothing is wrong.
pub fn warning_line(check: &WorldCheck) -> Option<String> {
    let guid = check.configured_guid.as_deref().unwrap_or("?");
    match check.verdict {
        WorldVerdict::Fresh | WorldVerdict::Ok => None,
        WorldVerdict::MissingSave => {
            let others = &check.healthy_other_guids;
            if others.is_empty() {
                Some(format!(
                    "[LOCAL] WORLD WARNING: DedicatedServerName={guid} has no SaveGames/0/{guid}/Level.sav \
                     — the server will mint a brand-new blank world (day 1)."
                ))
            } else {
                Some(format!(
                    "[LOCAL] WORLD WARNING: DedicatedServerName={guid} has no SaveGames/0/{guid}/Level.sav \
                     while saves exist under other GUIDs ({}) — the server will mint a blank world \
                     and your existing world will NOT load. Fix DedicatedServerName= in \
                     Config/WindowsServer/GameUserSettings.ini to the GUID you want.",
                    others.join(", ")
                ))
            }
        }
        WorldVerdict::BlankSave => Some(format!(
            "[LOCAL] WORLD WARNING: SaveGames/0/{guid}/Level.sav is only {} bytes — a blank \
             scaffold. The server is playing a fresh world; your real save is probably under \
             another GUID.",
            check.level_sav_bytes.unwrap_or(0)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_covers_missing_and_blank() {
        let missing = WorldCheck {
            verdict: WorldVerdict::MissingSave,
            configured_guid: Some("ABC".into()),
            level_sav_bytes: None,
            healthy_other_guids: vec!["REAL".into()],
        };
        let line = warning_line(&missing).unwrap();
        assert!(line.contains("WORLD WARNING"));
        assert!(line.contains("REAL"));
        assert!(line.contains("DedicatedServerName="));

        let fresh = WorldCheck {
            verdict: WorldVerdict::Fresh,
            configured_guid: None,
            level_sav_bytes: None,
            healthy_other_guids: vec![],
        };
        assert!(warning_line(&fresh).is_none());

        let ok = WorldCheck {
            verdict: WorldVerdict::Ok,
            configured_guid: Some("ABC".into()),
            level_sav_bytes: Some(90_000),
            healthy_other_guids: vec![],
        };
        assert!(warning_line(&ok).is_none());
    }

    #[tokio::test]
    async fn check_reads_configured_guid_and_saves() {
        let dir = std::env::temp_dir().join(format!("omnipal-world-check-{}", std::process::id()));
        let server = dir.join("server");
        let cfg = server.join("Config").join("WindowsServer");
        tokio::fs::create_dir_all(&cfg).await.unwrap();
        tokio::fs::write(
            cfg.join("GameUserSettings.ini"),
            "[GameUserSettings]\nDedicatedServerName=REALGUID\n",
        )
        .await
        .unwrap();
        let sav = server.join("SaveGames").join("0").join("REALGUID");
        tokio::fs::create_dir_all(&sav).await.unwrap();
        tokio::fs::write(sav.join("Level.sav"), vec![0u8; 4096])
            .await
            .unwrap();

        let first = check(&server).await;
        assert_eq!(first.configured_guid.as_deref(), Some("REALGUID"));
        assert!(matches!(first.verdict, WorldVerdict::BlankSave));

        tokio::fs::write(sav.join("Level.sav"), vec![0u8; 40_000])
            .await
            .unwrap();
        let second = check(&server).await;
        assert!(matches!(second.verdict, WorldVerdict::Ok));
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
