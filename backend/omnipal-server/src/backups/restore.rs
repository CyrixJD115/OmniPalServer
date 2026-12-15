//! Filesystem swaps behind a restore: pure path arithmetic over real trees,
//! so every case is unit-tested without a server.
//!
//! Invariants every restore keeps:
//!
//! * The tree being replaced is *moved* (not copied) under a per-restore
//!   `keep/` folder first, so the swap itself is cheap and undoable.
//! * The game's own `backup/` folder is never destroyed. When a world is
//!   replaced, its `backup/` is carried from the old world into the new one
//!   unless the replacement carries one of its own.
//! * Only trees the source actually carries are touched. A world-only
//!   export leaves the configs and every other world alone.
//! * Files the panel does not know about are left in place.

use crate::backups::native::{self, NativeBackup, NativeKind};
use anyhow::Context;
use omnipal_core::paths::InstancePaths;
use std::path::{Path, PathBuf};

/// Top-level archive directories, mirrored here for the `keep/` layout.
const SAVED: &str = "Saved";
const PANEL: &str = "Panel";
const MODS: &str = "Mods";

/// Copy a tree (or a single file) over `to`. Existing files are
/// overwritten; files that are not in `from` are left alone. Symlinks are
/// never followed.
pub fn copy_over(from: &Path, to: &Path) -> anyhow::Result<()> {
    let meta =
        std::fs::symlink_metadata(from).with_context(|| format!("stat {}", from.display()))?;
    if meta.file_type().is_symlink() {
        anyhow::bail!("refusing to copy a symlink: {}", from.display());
    }
    if meta.is_file() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        return std::fs::copy(from, to)
            .with_context(|| format!("copy {} to {}", from.display(), to.display()))
            .map(|_| ());
    }
    for entry in walkdir::WalkDir::new(from).follow_links(false) {
        let entry = entry?;
        let target = to.join(entry.path().strip_prefix(from)?);
        let file_type = entry.file_type();
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if file_type.is_file() {
            std::fs::create_dir_all(target.parent().context("no parent")?)?;
            std::fs::copy(entry.path(), &target)
                .with_context(|| format!("copy {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn remove_tree(path: &Path) {
    if path.is_dir() {
        let _ = std::fs::remove_dir_all(path);
    } else {
        let _ = std::fs::remove_file(path);
    }
}

/// Move `live` to `kept`, creating parents. A missing `live` is fine.
/// Falls back to copy + delete when the two are on different filesystems.
pub fn move_aside(live: &Path, kept: &Path) -> anyhow::Result<()> {
    if let Some(parent) = kept.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(live, kept) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => {
            copy_over(live, kept)?;
            remove_tree(live);
            Ok(())
        }
    }
}

/// Replace the directory `live` with the tree at `replacement`. The old
/// tree ends up at `kept`. `replacement` may live under `kept` (it is only
/// read after the move).
pub fn swap_dir(live: &Path, replacement: &Path, kept: &Path) -> anyhow::Result<()> {
    move_aside(live, kept)?;
    std::fs::create_dir_all(live)?;
    copy_over(replacement, live)
}

/// Replace one world directory, carrying the game's `backup/` folder over
/// so the game keeps pruning snapshots it already took.
pub fn swap_world(live_world: &Path, replacement: &Path, kept_world: &Path) -> anyhow::Result<()> {
    let had_backup = live_world.join("backup").is_dir();
    swap_dir(live_world, replacement, kept_world)?;
    let live_backup = live_world.join("backup");
    if had_backup && !live_backup.exists() {
        std::fs::rename(kept_world.join("backup"), &live_backup)
            .or_else(|_| copy_over(&kept_world.join("backup"), &live_backup))?;
    }
    Ok(())
}

/// Copy one Palworld snapshot back over its world.
///
/// * `World` snapshots replace the whole world folder. The old world is
///   kept at `keep/Saved/SaveGames/<account>/<world>`, and its `backup/`
///   folder is carried into the restored one.
/// * `LevelOnly` snapshots overwrite `Level.sav` alone; the previous file
///   is kept where the world copy would have gone.
pub fn restore_native(save_games: &Path, backup: &NativeBackup, keep: &Path) -> anyhow::Result<()> {
    let live = native::world_dir(save_games, backup);
    let kept = keep
        .join(SAVED)
        .join("SaveGames")
        .join(&backup.account)
        .join(&backup.world);
    match backup.kind {
        NativeKind::World => {
            // The snapshot lives inside the world being swapped, so it is
            // read from its new place under `kept` after the move.
            let relative = backup
                .path
                .strip_prefix(&live)
                .context("snapshot outside its world")?;
            swap_world(&live, &kept.join(relative), &kept)
        }
        NativeKind::LevelOnly => {
            let target = live.join("Level.sav");
            if target.is_file() {
                std::fs::create_dir_all(&kept)?;
                std::fs::copy(&target, kept.join("Level.sav"))?;
            } else {
                std::fs::create_dir_all(&live)?;
            }
            std::fs::copy(&backup.path, &target)
                .with_context(|| format!("restore {}", backup.path.display()))?;
            Ok(())
        }
    }
}

/// Replace every top-level entry an extracted archive carries under
/// `Saved/`. `SaveGames/<account>/<world>` folders are swapped one by one
/// (other worlds stay untouched, each keeping its `backup/`); everything
/// else (`Config/`, …) is swapped whole.
pub fn restore_saved(server: &Path, staging_saved: &Path, keep: &Path) -> anyhow::Result<()> {
    let entries = std::fs::read_dir(staging_saved)
        .with_context(|| format!("read {}", staging_saved.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let staged = entry.path();
        let live = server.join(&name);
        if name == "SaveGames" && staged.is_dir() {
            let kept_root = keep.join(SAVED).join(&name);
            for account in std::fs::read_dir(&staged)?.flatten() {
                let account_name = account.file_name();
                let account_dir = account.path();
                if account_dir.is_dir() {
                    for world in std::fs::read_dir(&account_dir)?.flatten() {
                        let world_path = world.path();
                        let kept = kept_root.join(&account_name).join(world.file_name());
                        if world_path.is_dir() {
                            swap_world(
                                &live.join(&account_name).join(world.file_name()),
                                &world_path,
                                &kept,
                            )?;
                        } else if world_path.is_file() {
                            copy_over(
                                &world_path,
                                &live.join(&account_name).join(world.file_name()),
                            )?;
                        }
                    }
                } else if account_dir.is_file() {
                    copy_over(&account_dir, &live.join(&account_name))?;
                }
            }
        } else if staged.is_dir() {
            swap_dir(&live, &staged, &keep.join(SAVED).join(&name))?;
        } else if staged.is_file() {
            let kept = keep.join(SAVED).join(&name);
            if live.is_file() {
                std::fs::create_dir_all(kept.parent().context("no parent")?)?;
                std::fs::copy(&live, &kept)?;
            }
            copy_over(&staged, &live)?;
        }
    }
    Ok(())
}

/// Restore the optional sections an archive may carry: the panel's
/// whitelist and bans (`Panel/`) and the mod trees (`Mods/`). Only the
/// sections asked for, and only the entries present, are touched.
pub fn restore_extras(
    staging: &Path,
    paths: &InstancePaths,
    keep: &Path,
    panel: bool,
    mods: bool,
) -> anyhow::Result<()> {
    if panel {
        let bans: PathBuf = paths.root.join("bans.yaml");
        for (name, target) in [
            ("whitelist.yaml", &paths.whitelist_path),
            ("bans.yaml", &bans),
        ] {
            let source = staging.join(PANEL).join(name);
            if !source.is_file() {
                continue;
            }
            let kept = keep.join(PANEL).join(name);
            if target.is_file() {
                std::fs::create_dir_all(kept.parent().context("no parent")?)?;
                std::fs::copy(target, &kept)?;
            }
            copy_over(&source, target)?;
        }
    }
    if mods {
        for (name, target) in [
            ("mods", &paths.mods),
            ("logicmods", &paths.logicmods),
            ("pakmods", &paths.pakmods),
        ] {
            let source = staging.join(MODS).join(name);
            if source.is_dir() {
                swap_dir(target, &source, &keep.join(MODS).join(name))?;
            }
        }
        // Native mods: each archived Win64 entry replaces its live twin;
        // the rest of Win64 (game binaries, UE4SS core) is never touched.
        let native = staging.join(MODS).join("native");
        if let Ok(entries) = std::fs::read_dir(&native) {
            let mut restored = Vec::new();
            for entry in entries.flatten() {
                let name = entry.file_name();
                let live = paths.win64.join(&name);
                let kept = keep.join(MODS).join("native").join(&name);
                if entry.file_type()?.is_dir() {
                    swap_dir(&live, &entry.path(), &kept)?;
                } else {
                    if live.is_file() {
                        std::fs::create_dir_all(kept.parent().context("no parent")?)?;
                        std::fs::copy(&live, &kept)?;
                    }
                    copy_over(&entry.path(), &live)?;
                }
                restored.push(name.to_string_lossy().into_owned());
            }
            crate::palworld::native_mods::record(&paths.native_manifest_path, restored)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn read(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap()
    }

    /// A live world with two native snapshots.
    fn live_world(save_games: &Path) -> PathBuf {
        let world = save_games.join("0/WORLD");
        write(&world.join("Level.sav"), b"live-level");
        write(&world.join("LevelMeta.sav"), b"live-meta");
        write(&world.join("Players/P.sav"), b"live-player");
        write(
            &world.join("backup/world/Dated_1/Level.sav"),
            b"snap1-level",
        );
        write(
            &world.join("backup/world/Dated_1/Players/P.sav"),
            b"snap1-player",
        );
        write(
            &world.join("backup/world/Dated_2/Level.sav"),
            b"snap2-level",
        );
        write(&world.join("backup/World-0.sav"), b"loose-level");
        world
    }

    fn world_snapshot(save_games: &Path, name: &str) -> NativeBackup {
        native::scan(save_games, Some("WORLD"))
            .into_iter()
            .find(|b| b.name == name)
            .unwrap()
    }

    #[test]
    fn swap_world_carries_the_games_backup_folder() {
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames");
        let world = live_world(&save_games);
        let staged = dir.path().join("staging");
        write(&staged.join("Level.sav"), b"archive-level");
        write(&staged.join("Players/P.sav"), b"archive-player");
        let kept = dir.path().join("keep/Saved/SaveGames/0/WORLD");
        swap_world(&world, &staged, &kept).unwrap();

        assert_eq!(read(&world.join("Level.sav")), b"archive-level");
        assert_eq!(read(&world.join("Players/P.sav")), b"archive-player");
        assert!(
            !world.join("LevelMeta.sav").exists(),
            "replaced, not overlaid"
        );
        // The displaced world is kept whole, minus the backups it no longer owns.
        assert_eq!(read(&kept.join("Level.sav")), b"live-level");
        assert_eq!(read(&kept.join("LevelMeta.sav")), b"live-meta");
        assert!(!kept.join("backup").exists());
        // Every native snapshot survived.
        assert_eq!(
            read(&world.join("backup/world/Dated_1/Level.sav")),
            b"snap1-level"
        );
        assert_eq!(read(&world.join("backup/World-0.sav")), b"loose-level");
        assert_eq!(native::scan(&save_games, None).len(), 3);
    }

    #[test]
    fn swap_world_into_a_missing_world() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staging");
        write(&staged.join("Level.sav"), b"archive-level");
        let live = dir.path().join("server/SaveGames/0/GONE");
        swap_world(&live, &staged, &dir.path().join("keep")).unwrap();
        assert_eq!(read(&live.join("Level.sav")), b"archive-level");
    }

    #[test]
    fn restore_native_world_snapshot_keeps_the_rest_of_the_history() {
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames");
        let world = live_world(&save_games);
        let snapshot = world_snapshot(&save_games, "world/Dated_1");
        let keep = dir.path().join("keep");
        restore_native(&save_games, &snapshot, &keep).unwrap();

        assert_eq!(read(&world.join("Level.sav")), b"snap1-level");
        assert_eq!(read(&world.join("Players/P.sav")), b"snap1-player");
        assert!(
            !world.join("LevelMeta.sav").exists(),
            "exactly the snapshot"
        );
        let kept = keep.join("Saved/SaveGames/0/WORLD");
        assert_eq!(read(&kept.join("Level.sav")), b"live-level");
        assert_eq!(read(&kept.join("Players/P.sav")), b"live-player");
        // All three snapshots are still listed, the restored one included.
        let after = native::scan(&save_games, None);
        assert_eq!(after.len(), 3);
        assert!(after.iter().any(|b| b.name == "world/Dated_1"));
        assert_eq!(
            read(&world.join("backup/world/Dated_2/Level.sav")),
            b"snap2-level"
        );
    }

    #[test]
    fn restore_native_level_only_changes_one_file() {
        let dir = tempfile::tempdir().unwrap();
        let save_games = dir.path().join("SaveGames");
        let world = live_world(&save_games);
        let loose = world_snapshot(&save_games, "World-0.sav");
        assert_eq!(loose.kind, NativeKind::LevelOnly);
        let keep = dir.path().join("keep");
        restore_native(&save_games, &loose, &keep).unwrap();

        assert_eq!(read(&world.join("Level.sav")), b"loose-level");
        assert_eq!(
            read(&world.join("Players/P.sav")),
            b"live-player",
            "players untouched"
        );
        assert_eq!(read(&world.join("LevelMeta.sav")), b"live-meta");
        assert_eq!(
            read(&keep.join("Saved/SaveGames/0/WORLD/Level.sav")),
            b"live-level"
        );
    }

    #[test]
    fn restore_saved_touches_only_what_the_archive_carries() {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path().join("server");
        let world_a = live_world(&server.join("SaveGames"));
        write(&server.join("SaveGames/0/WORLD_B/Level.sav"), b"b-level");
        write(
            &server.join("Config/WindowsServer/PalWorldSettings.ini"),
            b"old-ini",
        );
        write(&server.join("Logs/x.log"), b"log");
        write(&server.join("Mystery/data.bin"), b"mystery");

        let staging = dir.path().join("staging/Saved");
        write(
            &staging.join("SaveGames/0/WORLD/Level.sav"),
            b"archive-level",
        );
        write(
            &staging.join("Config/WindowsServer/PalWorldSettings.ini"),
            b"new-ini",
        );
        let keep = dir.path().join("keep");
        restore_saved(&server, &staging, &keep).unwrap();

        // WORLD replaced, its native history kept; WORLD_B untouched.
        assert_eq!(read(&world_a.join("Level.sav")), b"archive-level");
        assert!(world_a.join("backup/world/Dated_1").is_dir());
        assert_eq!(
            read(&server.join("SaveGames/0/WORLD_B/Level.sav")),
            b"b-level"
        );
        // Config replaced whole; entries the archive lacks are left alone.
        assert_eq!(
            read(&server.join("Config/WindowsServer/PalWorldSettings.ini")),
            b"new-ini"
        );
        assert_eq!(read(&server.join("Logs/x.log")), b"log");
        assert_eq!(read(&server.join("Mystery/data.bin")), b"mystery");
        // The displaced trees are kept.
        assert_eq!(
            read(&keep.join("Saved/SaveGames/0/WORLD/Level.sav")),
            b"live-level"
        );
        assert_eq!(
            read(&keep.join("Saved/Config/WindowsServer/PalWorldSettings.ini")),
            b"old-ini"
        );
        assert_eq!(native::scan(&server.join("SaveGames"), None).len(), 3);
    }

    #[test]
    fn restore_extras_swaps_only_the_selected_sections() {
        let dir = tempfile::tempdir().unwrap();
        let paths = InstancePaths::new(&dir.path().join("data"), "instance");
        write(&paths.whitelist_path, b"old-whitelist");
        write(&paths.root.join("bans.yaml"), b"old-bans");
        write(&paths.mods.join("mods.txt"), b"OldMod");
        write(&paths.logicmods.join("Old.pak"), b"old-pak");
        write(
            &paths.win64.join("PalServer-Win64-Shipping-Cmd.exe"),
            b"game",
        );
        write(&paths.win64.join("d3d9.dll"), b"old-proxy");

        let staging = dir.path().join("staging");
        write(&staging.join("Panel/whitelist.yaml"), b"new-whitelist");
        write(&staging.join("Panel/bans.yaml"), b"new-bans");
        write(&staging.join("Mods/mods/mods.txt"), b"NewMod");
        write(&staging.join("Mods/logicmods/New.pak"), b"new-pak");
        write(&staging.join("Mods/native/d3d9.dll"), b"new-proxy");
        write(&staging.join("Mods/native/PalDefender/Config.json"), b"{}");

        // Panel only: mods untouched.
        restore_extras(&staging, &paths, &dir.path().join("keep-1"), true, false).unwrap();
        assert_eq!(read(&paths.whitelist_path), b"new-whitelist");
        assert_eq!(read(&paths.root.join("bans.yaml")), b"new-bans");
        assert_eq!(read(&paths.mods.join("mods.txt")), b"OldMod");
        assert_eq!(read(&paths.logicmods.join("Old.pak")), b"old-pak");

        // Mods only: replaced whole, missing sections untouched.
        let keep = dir.path().join("keep-2");
        restore_extras(&staging, &paths, &keep, false, true).unwrap();
        assert_eq!(read(&paths.mods.join("mods.txt")), b"NewMod");
        assert!(
            !paths.logicmods.join("Old.pak").exists(),
            "replaced, not overlaid"
        );
        assert!(paths.logicmods.join("New.pak").is_file());
        // Native entries replace their live twins; game binaries stay.
        assert_eq!(read(&paths.win64.join("d3d9.dll")), b"new-proxy");
        assert_eq!(read(&paths.win64.join("PalDefender/Config.json")), b"{}");
        assert_eq!(
            read(&paths.win64.join("PalServer-Win64-Shipping-Cmd.exe")),
            b"game",
            "not in the archive"
        );
        assert_eq!(read(&keep.join("Mods/native/d3d9.dll")), b"old-proxy");
        assert_eq!(read(&keep.join("Mods/mods/mods.txt")), b"OldMod");
        assert_eq!(read(&keep.join("Mods/logicmods/Old.pak")), b"old-pak");

        // Nothing asked for, nothing touched.
        restore_extras(&staging, &paths, &dir.path().join("keep-3"), false, false).unwrap();
        assert_eq!(read(&paths.mods.join("mods.txt")), b"NewMod");
    }
}
