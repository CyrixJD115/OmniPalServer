//! Palworld's own rolling world backups (the game's `bIsUseBackupSaveData`).
//!
//! The game writes snapshots under
//! `Pal/Saved/SaveGames/<account>/<WorldID>/backup/` and prunes them itself
//! (5 per 30 s, 6 per 10 min, 12 per hour, 7 per day). The panel never
//! writes there: it lists the snapshots, copies them out (export), or copies
//! one back over its world (restore).
//!
//! Two on-disk shapes are known — dated folders holding a full world copy
//! (`backup/world/Dated_2026.11.30-04.00.00/Level.sav` + `Players/`) and the
//! older loose `Level.sav` copies (`backup/World-2026.11.30-04.00.00.sav`).
//! The official docs do not publish the layout, so the scanner accepts both
//! and anything else that looks like a world snapshot; a game update that
//! reshuffles the folder keeps working.

use chrono::{DateTime, Utc};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeKind {
    /// A folder holding a full world copy (`Level.sav`, `Players/`, …).
    World,
    /// A loose `Level.sav` copy; restoring it replaces only that file.
    LevelOnly,
}

/// One snapshot as the game left it on disk.
#[derive(Clone, Debug)]
pub struct NativeBackup {
    /// `<account>/<world>/backup/<…>` relative to `SaveGames/`. This is the
    /// only handle the native routes accept; it is never turned into a path
    /// directly (see [`resolve`]).
    pub id: String,
    /// The folder under `SaveGames/` (`0` on a dedicated server).
    pub account: String,
    /// World folder name — the server-minted world id.
    pub world: String,
    /// Folder or file name inside `backup/` (`world/Dated_…` when nested).
    pub name: String,
    pub kind: NativeKind,
    pub path: PathBuf,
    pub created: DateTime<Utc>,
    pub bytes: u64,
    pub files: u64,
    /// Belongs to the world the server loads.
    pub active: bool,
}

impl NativeBackup {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "account": self.account,
            "world": self.world,
            "name": self.name,
            "kind": self.kind,
            "created": self.created.to_rfc3339(),
            "bytes": self.bytes,
            "files": self.files,
            "active": self.active,
        })
    }
}

/// Per-world rollup of a scanned list.
#[derive(Clone, Debug, Serialize)]
pub struct WorldSummary {
    /// `<account>/<world>`.
    pub id: String,
    pub name: String,
    pub active: bool,
    pub count: usize,
    pub bytes: u64,
}

/// The world folder a snapshot belongs to.
pub fn world_dir(save_games: &Path, backup: &NativeBackup) -> PathBuf {
    save_games.join(&backup.account).join(&backup.world)
}

fn is_snapshot_dir(dir: &Path) -> bool {
    dir.join("Level.sav").is_file()
}

fn size_of(path: &Path) -> (u64, u64) {
    let (mut bytes, mut files) = (0u64, 0u64);
    for entry in walkdir::WalkDir::new(path).follow_links(false) {
        let Ok(entry) = entry else { continue };
        if entry.file_type().is_symlink() || !entry.file_type().is_file() {
            continue;
        }
        files += 1;
        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
    }
    (bytes, files)
}

fn modified(path: &Path) -> DateTime<Utc> {
    std::fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .map(DateTime::<Utc>::from)
        .unwrap_or_else(|_| Utc::now())
}

fn push(
    out: &mut Vec<NativeBackup>,
    account: &str,
    world: &str,
    name: String,
    kind: NativeKind,
    path: PathBuf,
) {
    let created = modified(&path);
    let (bytes, files) = size_of(&path);
    out.push(NativeBackup {
        // Joined by hand so the id never carries a platform separator.
        id: format!("{account}/{world}/backup/{name}"),
        account: account.to_owned(),
        world: world.to_owned(),
        name,
        kind,
        created,
        bytes,
        files,
        path,
        active: false,
    });
}

fn collect(backup: &Path, account: &str, world: &str, out: &mut Vec<NativeBackup>) {
    let Ok(entries) = std::fs::read_dir(backup) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            if is_snapshot_dir(&path) {
                push(out, account, world, name, NativeKind::World, path);
                continue;
            }
            // A grouping folder (`world/`): its children are the snapshots.
            let Ok(children) = std::fs::read_dir(&path) else {
                continue;
            };
            for child in children.flatten() {
                let child_name = child.file_name().to_string_lossy().into_owned();
                if child_name.starts_with('.')
                    || !child.file_type().is_ok_and(|t| t.is_dir())
                    || !is_snapshot_dir(&child.path())
                {
                    continue;
                }
                push(
                    out,
                    account,
                    world,
                    format!("{name}/{child_name}"),
                    NativeKind::World,
                    child.path(),
                );
            }
        } else if file_type.is_file() && name.to_ascii_lowercase().ends_with(".sav") {
            push(out, account, world, name, NativeKind::LevelOnly, path);
        }
    }
}

/// Every native snapshot under `save_games`, newest first.
pub fn scan(save_games: &Path, active_world: Option<&str>) -> Vec<NativeBackup> {
    let mut out = Vec::new();
    let Ok(groups) = std::fs::read_dir(save_games) else {
        return out;
    };
    for group in groups.flatten() {
        if !group.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let account = group.file_name().to_string_lossy().into_owned();
        if account.starts_with('.') {
            continue;
        }
        let Ok(worlds) = std::fs::read_dir(group.path()) else {
            continue;
        };
        for world in worlds.flatten() {
            if !world.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let world_name = world.file_name().to_string_lossy().into_owned();
            if world_name.starts_with('.') {
                continue;
            }
            collect(
                &world.path().join("backup"),
                &account,
                &world_name,
                &mut out,
            );
        }
    }
    for backup in &mut out {
        backup.active = active_world == Some(backup.world.as_str());
    }
    out.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Look a snapshot up by id. The tree is re-scanned and the id compared
/// against what is really there, so no id can ever name a file the game did
/// not write (traversal, the live `Level.sav`, anything outside `backup/`).
pub fn resolve(save_games: &Path, active_world: Option<&str>, id: &str) -> Option<NativeBackup> {
    if id.is_empty() || id.len() > 512 || id.contains(['\\', '\0']) {
        return None;
    }
    scan(save_games, active_world)
        .into_iter()
        .find(|backup| backup.id == id)
}

/// Worlds in newest-snapshot order.
pub fn worlds(list: &[NativeBackup]) -> Vec<WorldSummary> {
    let mut out: Vec<WorldSummary> = Vec::new();
    for backup in list {
        let id = format!("{}/{}", backup.account, backup.world);
        match out.iter_mut().find(|w| w.id == id) {
            Some(existing) => {
                existing.count += 1;
                existing.bytes += backup.bytes;
            }
            None => out.push(WorldSummary {
                id,
                name: backup.world.clone(),
                active: backup.active,
                count: 1,
                bytes: backup.bytes,
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn touch(path: &Path, ago_secs: u64) {
        let file = std::fs::File::open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(ago_secs))
            .unwrap();
    }

    fn snapshot(dir: &Path, level: &[u8]) {
        std::fs::create_dir_all(dir.join("Players")).unwrap();
        std::fs::write(dir.join("Level.sav"), level).unwrap();
        std::fs::write(dir.join("Players/P.sav"), b"player").unwrap();
    }

    /// `SaveGames/0/<world>/backup/…` with both known layouts plus junk.
    fn layouts(save_games: &Path) {
        let backup = save_games.join("0/AAAAAAAA/backup");
        snapshot(&backup.join("world/Dated_2026.11.30-04.00.00"), &[1u8; 100]);
        snapshot(&backup.join("world/Dated_2026.11.30-03.30.00"), &[2u8; 300]);
        std::fs::write(backup.join("World-2026.11.29-10.00.00.sav"), vec![3u8; 50]).unwrap();
        // Neither layout: ignored.
        std::fs::create_dir_all(backup.join("players")).unwrap();
        std::fs::write(backup.join("players/steam-123.sav"), b"p").unwrap();
        std::fs::create_dir_all(backup.join("world/notes")).unwrap();
        std::fs::write(backup.join("world/notes/readme.txt"), b"x").unwrap();
        std::fs::write(
            backup.join("world/Dated_2026.11.30-03.00.00.sav"),
            b"nested loose file: ignored",
        )
        .unwrap();
        std::fs::write(backup.join("notes.txt"), b"x").unwrap();
        std::fs::create_dir_all(backup.join(".hidden/Dated_x")).unwrap();
        std::fs::write(backup.join(".hidden/Dated_x/Level.sav"), b"dot").unwrap();

        // The live world itself: never a backup.
        std::fs::create_dir_all(save_games.join("0/AAAAAAAA/Players")).unwrap();
        std::fs::write(save_games.join("0/AAAAAAAA/Level.sav"), b"live").unwrap();

        // A second world on another account folder.
        let other = save_games.join("1/BBBBBBBB/backup/world/Dated_2026.11.28-01.00.00");
        snapshot(&other, &[4u8; 20]);

        // Pin the ages so ordering is not decided by filesystem tick order.
        touch(&backup.join("world/Dated_2026.11.30-04.00.00"), 60);
        touch(&backup.join("world/Dated_2026.11.30-03.30.00"), 3_600);
        touch(&backup.join("World-2026.11.29-10.00.00.sav"), 90_000);
        touch(&other, 200_000);
    }

    #[test]
    fn scan_reads_both_layouts_and_ignores_everything_else() {
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames");
        layouts(&save_games);
        let list = scan(&save_games, Some("AAAAAAAA"));
        let ids: Vec<&str> = list.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "0/AAAAAAAA/backup/world/Dated_2026.11.30-04.00.00",
                "0/AAAAAAAA/backup/world/Dated_2026.11.30-03.30.00",
                "0/AAAAAAAA/backup/World-2026.11.29-10.00.00.sav",
                "1/BBBBBBBB/backup/world/Dated_2026.11.28-01.00.00",
            ],
            "newest first, junk and the live world excluded"
        );
        assert_eq!(list[0].kind, NativeKind::World);
        assert_eq!(list[0].bytes, 100 + 6);
        assert_eq!(list[0].files, 2);
        assert_eq!(list[0].name, "world/Dated_2026.11.30-04.00.00");
        assert_eq!(list[0].world, "AAAAAAAA");
        assert!(list[0].active);
        assert_eq!(list[2].kind, NativeKind::LevelOnly);
        assert_eq!(list[2].bytes, 50);
        assert_eq!(list[2].files, 1);
        assert!(!list[3].active, "only the server's world is active");
        assert_eq!(
            list[3].path,
            save_games.join("1/BBBBBBBB/backup/world/Dated_2026.11.28-01.00.00")
        );

        let worlds = worlds(&list);
        assert_eq!(worlds.len(), 2);
        assert_eq!(worlds[0].id, "0/AAAAAAAA");
        assert_eq!(worlds[0].count, 3);
        assert_eq!(worlds[0].bytes, 100 + 6 + 300 + 6 + 50);
        assert!(worlds[0].active);
        assert_eq!(worlds[1].id, "1/BBBBBBBB");
        assert_eq!(worlds[1].count, 1);
    }

    #[test]
    fn scan_copes_with_no_save_games_at_all() {
        let dir = tempfile::tempdir().unwrap();
        assert!(scan(&dir.path().join("missing"), None).is_empty());
        std::fs::create_dir_all(dir.path().join("SaveGames/0/CCCCCCCC")).unwrap();
        assert!(scan(&dir.path().join("SaveGames"), None).is_empty());
    }

    #[test]
    fn resolve_only_returns_real_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames");
        layouts(&save_games);
        let id = "0/AAAAAAAA/backup/world/Dated_2026.11.30-04.00.00";
        let found = resolve(&save_games, None, id).unwrap();
        assert_eq!(found.id, id);
        assert_eq!(found.kind, NativeKind::World);
        assert_eq!(
            world_dir(&save_games, &found),
            save_games.join("0/AAAAAAAA")
        );

        for bad in [
            "",
            "0/AAAAAAAA/Level.sav",
            "0/AAAAAAAA/backup/../Level.sav",
            "../../etc/passwd",
            "0/AAAAAAAA/backup/players/steam-123.sav",
            "0/AAAAAAAA/backup/world/notes/readme.txt",
            "0/AAAAAAAA/backup/world/Dated_2026.11.30-03.00.00.sav",
            // Near miss on a real name.
            "0/AAAAAAAA/backup/world/Dated_2026.11.30-04.00.0",
        ] {
            assert!(resolve(&save_games, None, bad).is_none(), "{bad}");
        }
        let long = "x".repeat(600);
        assert!(resolve(&save_games, None, &long).is_none());
    }
}
