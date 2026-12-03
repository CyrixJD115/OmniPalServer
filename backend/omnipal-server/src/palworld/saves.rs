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

#[derive(Clone, Debug, Serialize, Default)]
pub struct SaveWorld {
    /// The directory name (a GUID-like id minted by the server).
    pub id: String,
    /// The `SaveGames/<n>/` group the world sits in (normally "0").
    pub group: String,
    /// Best-effort world name from `LevelMeta.sav` (zlib-compressed saves
    /// only; None when the blob uses Oodle or the name is not found).
    pub name: Option<String>,
    /// `WorldOption.sav` present — its values override PalWorldSettings.ini.
    pub has_world_option: bool,
    pub player_files: usize,
    pub backup_bytes: u64,
    pub size_bytes: u64,
    pub modified: f64,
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
            let player_files = std::fs::read_dir(&players_dir)
                .map(|entries| {
                    entries
                        .flatten()
                        .filter(|e| {
                            let n = e.file_name().to_string_lossy().to_lowercase();
                            n.ends_with(".sav") && !n.ends_with("_dps.sav")
                        })
                        .count()
                })
                .unwrap_or(0);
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
                .and_then(|bytes| world_name_from_level_meta(&bytes));
            out.push(SaveWorld {
                id,
                group: group_name.clone(),
                name,
                has_world_option: path.join("WorldOption.sav").is_file(),
                player_files,
                backup_bytes,
                size_bytes,
                modified,
            });
        }
    }
    out.sort_by(|a, b| b.modified.total_cmp(&a.modified));
    out
}

/// Best-effort world name from `LevelMeta.sav`: zlib (`PlZ`) payloads only —
/// Oodle (`PlM`) blobs are left unparsed rather than half-read.
///
/// GVAS serialises a `StrProperty` as `name\0 StrProperty\0 size:u64 pad:u8
/// len:u32 bytes`; the world meta's `WorldName` is the only such field, so
/// the marker is searched directly instead of parsing the whole tree.
fn world_name_from_level_meta(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 16 || &bytes[0..3] != b"PlZ" {
        return None;
    }
    let mut decoder = flate2::read::ZlibDecoder::new(&bytes[12..]);
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut data).ok()?;
    let marker = b"WorldName\0StrProperty\0";
    let idx = find(&data, marker)?;
    let after = &data[idx + marker.len()..];
    if after.len() < 8 + 1 + 4 {
        return None;
    }
    // size:u64 (ignored), pad:u8, len:u32
    let len = u32::from_le_bytes(after[9..13].try_into().ok()?) as usize;
    if len == 0 || len > 4096 || 13 + len > after.len() {
        return None;
    }
    let raw = &after[13..13 + len];
    let text = std::str::from_utf8(raw).ok()?.trim_end_matches('\0');
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    (!clean.is_empty()).then_some(clean)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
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

    #[test]
    fn zlib_level_meta_yields_the_world_name() {
        use flate2::Compression;
        use flate2::write::ZlibEncoder;
        use std::io::Write;
        // GVAS StrProperty: name\0 StrProperty\0 size:u64 pad:u8 len:u32 bytes
        let name = b"Pal HQ";
        let mut payload = b"GVAS\0SaveData\0WorldName\0StrProperty\0".to_vec();
        payload.extend_from_slice(&(4 + name.len() as u64 + 1).to_le_bytes());
        payload.push(0);
        payload.extend_from_slice(&(name.len() as u32 + 1).to_le_bytes());
        payload.extend_from_slice(name);
        payload.push(0);
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&payload).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut blob = b"PlZ".to_vec();
        blob.push(0x31);
        blob.extend_from_slice(&[0u8; 8]);
        blob.extend_from_slice(&compressed);
        assert_eq!(world_name_from_level_meta(&blob).as_deref(), Some("Pal HQ"));
        let mut oodle = b"PlM".to_vec();
        oodle.extend_from_slice(&[0u8; 16]);
        assert_eq!(world_name_from_level_meta(&oodle), None);
    }
}
