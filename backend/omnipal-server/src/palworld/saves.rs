//! Save-world discovery: what lives under `Pal/Saved/SaveGames/` and which
//! world the server loads.
//!
//! Dedicated servers keep worlds in `SaveGames/0/<world-id>/`; each world
//! holds `Level.sav` (the world), `LevelMeta.sav` (world name + day),
//! `WorldOption.sav` (world-baked settings that OVERRIDE
//! `PalWorldSettings.ini` when present), `Players/<guid>.sav` (one file per
//! character) and the game's own rolling `backup/` folder. `.sav` files are
//! compressed UE GVAS blobs — not JSON — so this module only reads
//! structure, sizes, and (best effort) the world name, never gameplay data.

use serde::Serialize;
use std::path::Path;

use super::gvas;

#[derive(Clone, Debug, Serialize, Default)]
pub struct SaveWorld {
    /// The directory name (a GUID-like id minted by the server).
    pub id: String,
    /// The `SaveGames/<n>/` group the world sits in (normally "0").
    pub group: String,
    /// World name parsed from `LevelMeta.sav` (None for Oodle-compressed
    /// blobs, which need the Oodle SDK, or when the field is absent).
    pub name: Option<String>,
    /// `WorldOption.sav` present — its values override PalWorldSettings.ini.
    pub has_world_option: bool,
    pub player_files: usize,
    /// Parsed character facts per player file (bounded; Oodle saves and
    /// unparseable files are skipped).
    pub players: Vec<PlayerFact>,
    pub backup_bytes: u64,
    pub size_bytes: u64,
    pub modified: f64,
}

/// One parsed `Players/<guid>.sav` (bounded listing).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PlayerFact {
    /// The save file stem (the character's in-save GUID).
    pub file: String,
    /// Character name (`NickName`), when the blob was parseable.
    pub name: Option<String>,
    pub level: Option<i64>,
}

/// World ids are the server-minted folder names: 32 hex chars, or the
/// dashed GUID form used by older/co-op saves.
fn looks_like_world(id: &str) -> bool {
    let hex = id.chars().all(|c| c.is_ascii_hexdigit());
    let dashed = id.len() == 36 && id.chars().filter(|c| *c == '-').count() == 4;
    (id.len() == 32 && hex) || dashed
}

/// Every world under `SaveGames/`, sorted by modification time (newest
/// first).
pub fn list_worlds(save_games_dir: &Path) -> Vec<SaveWorld> {
    let mut out = Vec::new();
    let Ok(groups) = std::fs::read_dir(save_games_dir) else {
        return out;
    };
    for group in groups.flatten() {
        if !group.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let group_name = group.file_name().to_string_lossy().into_owned();
        if group_name.starts_with('.') {
            continue;
        }
        let Ok(worlds) = std::fs::read_dir(group.path()) else {
            continue;
        };
        for world in worlds.flatten() {
            if !world.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let path = world.path();
            let id = world.file_name().to_string_lossy().into_owned();
            if id.starts_with('.') || !looks_like_world(&id) {
                continue;
            }
            let players_dir = path.join("Players");
            // Facts per player file: bounded so a huge roster cannot stall
            // the listing (each parse is a decompress + tree walk).
            const MAX_PLAYER_PARSE: usize = 64;
            const MAX_PLAYER_BYTES: usize = 48 * 1024 * 1024;
            let mut player_files = 0usize;
            let mut players = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&players_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let lower = name.to_lowercase();
                    if !lower.ends_with(".sav") || lower.ends_with("_dps.sav") {
                        continue;
                    }
                    player_files += 1;
                    if players.len() >= MAX_PLAYER_PARSE {
                        continue;
                    }
                    let Ok(meta) = entry.metadata() else { continue };
                    if meta.len() as usize > MAX_PLAYER_BYTES {
                        continue;
                    }
                    if let Ok(bytes) = std::fs::read(entry.path()) {
                        let facts = gvas::player_facts(&bytes);
                        if facts.name.is_some() || facts.level.is_some() {
                            players.push(PlayerFact {
                                file: name.trim_end_matches(".sav").to_owned(),
                                name: facts.name,
                                level: facts.level,
                            });
                        }
                    }
                }
            }
            players.sort_by(|a, b| {
                a.name
                    .as_deref()
                    .unwrap_or(&a.file)
                    .to_lowercase()
                    .cmp(&b.name.as_deref().unwrap_or(&b.file).to_lowercase())
            });
            let size_bytes = dir_size(&path);
            let backup_bytes = std::fs::metadata(path.join("backup"))
                .ok()
                .filter(|m| m.is_dir())
                .map(|_| dir_size(&path.join("backup")))
                .unwrap_or(0);
            let modified = world
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let meta_path = path.join("LevelMeta.sav");
            let name = std::fs::read(&meta_path)
                .ok()
                .and_then(|bytes| {
                    gvas::facts_from_sav(&bytes).and_then(|f| {
                        f.string("WorldName")
                            .map(|s| s.chars().filter(|c| !c.is_control()).collect::<String>())
                    })
                })
                .filter(|s| !s.is_empty());
            out.push(SaveWorld {
                id,
                group: group_name.clone(),
                name,
                has_world_option: path.join("WorldOption.sav").is_file(),
                player_files,
                players,
                backup_bytes,
                size_bytes,
                modified,
            });
        }
    }
    out.sort_by(|a, b| b.modified.total_cmp(&a.modified));
    out
}

/// The world the server loads, from
/// `Config/WindowsServer/GameUserSettings.ini` (`DedicatedServerName=`).
/// The file is created on first boot; before that the server uses its
/// built-in default.
pub fn active_world(server_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(
        server_dir
            .join("Config")
            .join("WindowsServer")
            .join("GameUserSettings.ini"),
    )
    .ok()?;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=')
            && k.trim().eq_ignore_ascii_case("DedicatedServerName")
        {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_owned());
            }
        }
    }
    None
}

fn dir_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_id_shapes() {
        assert!(looks_like_world("3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D4E"));
        assert!(!looks_like_world("3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D")); // 31
        assert!(looks_like_world("12345678-1234-1234-1234-123456789012"));
        assert!(!looks_like_world("backup"));
        assert!(!looks_like_world("not-a-world"));
    }

    #[test]
    fn worlds_are_discovered_with_options_and_players() {
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames").join("0");
        let world = save_games.join("3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D4E");
        std::fs::create_dir_all(world.join("Players")).unwrap();
        std::fs::write(world.join("Level.sav"), b"PlM-not-parsed").unwrap();
        std::fs::write(world.join("WorldOption.sav"), b"x").unwrap();
        std::fs::write(
            world.join("Players/AABBCCDD111122223333444455556677.sav"),
            b"x",
        )
        .unwrap();
        std::fs::write(
            world.join("Players/AABBCCDD111122223333444455556677_dps.sav"),
            b"x",
        )
        .unwrap();
        std::fs::create_dir_all(world.join("backup")).unwrap();
        std::fs::write(world.join("backup/old.sav"), b"xy").unwrap();
        std::fs::create_dir_all(save_games.join("random_folder")).unwrap();
        let worlds = list_worlds(&dir.path().join("SaveGames").join("missing"));
        assert!(worlds.is_empty());
        let worlds = list_worlds(&dir.path().join("SaveGames"));
        assert_eq!(worlds.len(), 1);
        let w = &worlds[0];
        assert_eq!(w.id, "3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D4E");
        assert_eq!(w.group, "0");
        assert!(w.has_world_option);
        assert_eq!(w.player_files, 1, "_dps.sav files are not players");
        assert!(w.backup_bytes >= 2);
        assert!(w.size_bytes > 0);
    }

    #[test]
    fn zlib_level_meta_and_players_parse_via_gvas() {
        use crate::palworld::gvas::testing::{props, test_save_blob, zlib_frame};
        use uesave::{Property, StructValue};
        // A real GVAS blob built through uesave's own writer.
        let meta = test_save_blob(props(&[(
            "SaveData",
            Property::Struct(StructValue::Struct(props(&[(
                "WorldName",
                Property::Str("Pal HQ".into()),
            )]))),
        )]));
        let player = test_save_blob(props(&[(
            "SaveData",
            Property::Struct(StructValue::Struct(props(&[
                ("NickName", Property::Str("Pal Trainer".into())),
                ("Level", Property::Int(42)),
            ]))),
        )]));
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames").join("0");
        let world = save_games.join("3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D4E");
        std::fs::create_dir_all(world.join("Players")).unwrap();
        std::fs::write(world.join("Level.sav"), b"PlM-oodle-not-parsed").unwrap();
        std::fs::write(world.join("LevelMeta.sav"), zlib_frame(&meta)).unwrap();
        std::fs::write(
            world.join("Players/AABBCCDD111122223333444455556677.sav"),
            zlib_frame(&player),
        )
        .unwrap();
        // An unparseable player file is counted but skipped for facts.
        std::fs::write(
            world.join("Players/CCBBCCDD111122223333444455556677.sav"),
            b"PlM-garbage",
        )
        .unwrap();
        let worlds = list_worlds(&dir.path().join("SaveGames"));
        assert_eq!(worlds.len(), 1);
        let w = &worlds[0];
        assert_eq!(w.name.as_deref(), Some("Pal HQ"));
        assert_eq!(w.player_files, 2);
        assert_eq!(w.players.len(), 1);
        assert_eq!(w.players[0].name.as_deref(), Some("Pal Trainer"));
        assert_eq!(w.players[0].level, Some(42));
        // An Oodle-compressed LevelMeta degrades to no name, never a guess.
        let mut oodle_meta = b"PlM".to_vec();
        oodle_meta.extend_from_slice(&[0u8; 13]);
        std::fs::write(world.join("LevelMeta.sav"), oodle_meta).unwrap();
        let worlds = list_worlds(&dir.path().join("SaveGames"));
        assert_eq!(worlds[0].name, None);
    }

    #[test]
    fn active_world_reads_game_user_settings() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("Config/WindowsServer");
        std::fs::create_dir_all(&cfg).unwrap();
        assert!(active_world(dir.path()).is_none());
        std::fs::write(
            cfg.join("GameUserSettings.ini"),
            "[/Script/Pal.PalGameUserSettings]\nDedicatedServerName=3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D4E\nbUseVSync=False\n",
        )
        .unwrap();
        assert_eq!(
            active_world(dir.path()).as_deref(),
            Some("3F8B9C2D1E4A5B6C7D8E9F0A1B2C3D4E")
        );
    }
}
