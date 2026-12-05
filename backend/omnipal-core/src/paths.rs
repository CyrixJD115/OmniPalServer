//! Data-directory resolution for the Docker-only panel.
//!
//! OmniPal runs as one container. Everything it persists lives under one
//! **data root** (default `/data` inside a container), which is the only
//! volume an operator needs to back up:
//!
//! ```text
//! <root>/
//! ├── config.toml        # optional; every key also has an env/CLI twin
//! ├── instances.yaml     # the instance registry
//! ├── users.yaml, roles.yaml, panel_settings.yaml, jwt_secret
//! ├── logs/              # panel log, audit.jsonl, per-instance console journals
//! ├── cache/             # generated docker build contexts
//! └── instances/<id>/    # one Palworld dedicated server each
//!     ├── game/          # == /palworld — the WHOLE server install, laid out
//!     │   │              #    exactly like a bare-metal dedicated server:
//!     │   ├── Pal/Saved/                    (Config/WindowsServer, SaveGames)
//!     │   ├── Pal/Binaries/Win64/           (server exe, UE4SS, PalDefender)
//!     │   ├── Pal/Binaries/Win64/Mods/      (UE4SS script mods + mods.txt)
//!     │   ├── Pal/Content/Paks/LogicMods/   (.pak)
//!     │   ├── nativemods/                   (native/proxy DLL mods)
//!     │   └── steamapps/                    (Steam appmanifest)
//!     ├── backups/       # panel-made archives
//!     ├── server_settings.yaml, backup_settings.yaml, whitelist.yaml, players.json
//!     └── logs/console/  # console journal
//! ```
//!
//! `game/` is bind-mounted as `/palworld` in the psp-palworld-server
//! container — one tree, no overlay mounts, so what the panel shows is
//! byte-for-byte what the game sees. (The Proton prefix lives in the
//! container's own layer under `/home/steam`, not in this tree.)

use std::path::{Path, PathBuf};

/// Marker file Docker creates in every container.
const DOCKER_MARKER: &str = "/.dockerenv";
/// The conventional data root inside the panel image.
pub const CONTAINER_DATA_DIR: &str = "/data";

/// The data root used when nothing is configured: `/data` inside a container
/// (or wherever `/data` is already a writable directory), else the platform
/// application-data directory so `cargo run` works on a developer machine.
pub fn default_data_root() -> anyhow::Result<PathBuf> {
    let container = Path::new(CONTAINER_DATA_DIR);
    let in_container = Path::new(DOCKER_MARKER).exists();
    if in_container || container.is_dir() {
        return Ok(container.to_path_buf());
    }
    platform_data_root()
}

/// `~/.local/share/omnipal` (XDG), `%LOCALAPPDATA%\OmniPal`, or
/// `~/Library/Application Support/omnipal`.
pub fn platform_data_root() -> anyhow::Result<PathBuf> {
    if cfg!(windows) {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("%LOCALAPPDATA% is not set"))?;
        Ok(base.join("OmniPal"))
    } else if cfg!(target_os = "macos") {
        Ok(home_dir()?
            .join("Library")
            .join("Application Support")
            .join("omnipal"))
    } else {
        let base = match std::env::var_os("XDG_DATA_HOME") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => home_dir()?.join(".local").join("share"),
        };
        Ok(base.join("omnipal"))
    }
}

fn home_dir() -> anyhow::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("$HOME is not set; cannot locate the user home directory"))
}

/// The panel-level layout derived from one data root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Layout {
    pub fn from_root(root: &Path) -> Self {
        Self {
            data_dir: root.to_path_buf(),
            logs_dir: root.join("logs"),
            cache_dir: root.join("cache"),
        }
    }
}

/// Everything on disk that belongs to one Palworld instance. All paths are
/// derived from `(data root, instance id)`; nothing is ever relative to the
/// working directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstancePaths {
    pub root: PathBuf,
    /// The whole server install, mounted as `/palworld` in the container.
    pub game: PathBuf,
    /// `Pal/Saved`: `Config/WindowsServer/*.ini` and `SaveGames/<world>/…`.
    pub server: PathBuf,
    /// UE4SS script mods (`Mods/<mod>/scripts/…` plus `mods.txt`).
    pub mods: PathBuf,
    /// UE4SS logic mods (`.pak`).
    pub logicmods: PathBuf,
    /// Native / proxy-DLL mods, synced into `Win64/` by the game container.
    pub nativemods: PathBuf,
    pub backups: PathBuf,
    pub logs: PathBuf,
    pub console: PathBuf,
    pub settings_path: PathBuf,
    pub backup_settings_path: PathBuf,
    pub whitelist_path: PathBuf,
    pub players_path: PathBuf,
    /// == /palworld/steamapps (Steam appmanifest for build ids).
    pub steamapps: PathBuf,
}

/// Where each pre-`game/` directory moved to, relative to the instance root.
/// Older panels bind-mounted these over a named volume; see
/// [`InstancePaths::legacy_dirs`].
const LEGACY_MOVES: [(&str, &str); 5] = [
    ("server", "game/Pal/Saved"),
    ("mods", "game/Pal/Binaries/Win64/Mods"),
    ("logicmods", "game/Pal/Content/Paks/LogicMods"),
    ("nativemods", "game/nativemods"),
    ("steamapps", "game/steamapps"),
];

impl InstancePaths {
    pub fn new(data_dir: &Path, id: &str) -> Self {
        let root = data_dir.join("instances").join(id);
        let logs = root.join("logs");
        let game = root.join("game");
        Self {
            server: game.join("Pal").join("Saved"),
            mods: game.join("Pal").join("Binaries").join("Win64").join("Mods"),
            logicmods: game.join("Pal").join("Content").join("Paks").join("LogicMods"),
            nativemods: game.join("nativemods"),
            steamapps: game.join("steamapps"),
            game,
            backups: root.join("backups"),
            console: logs.join("console"),
            settings_path: root.join("server_settings.yaml"),
            backup_settings_path: root.join("backup_settings.yaml"),
            whitelist_path: root.join("whitelist.yaml"),
            players_path: root.join("players.json"),
            logs,
            root,
        }
    }

    /// `Pal/Saved/Config/WindowsServer`, where `PalWorldSettings.ini` and
    /// `Engine.ini` live for a Windows dedicated server.
    pub fn config_dir(&self) -> PathBuf {
        self.server.join("Config").join("WindowsServer")
    }
    pub fn palworld_settings_path(&self) -> PathBuf {
        self.config_dir().join("PalWorldSettings.ini")
    }
    pub fn engine_ini_path(&self) -> PathBuf {
        self.config_dir().join("Engine.ini")
    }
    /// `Pal/Saved/SaveGames`, one directory per world.
    pub fn save_games_dir(&self) -> PathBuf {
        self.server.join("SaveGames")
    }
    /// UE4SS `Mods/mods.txt`: one mod folder per line, `;` disables.
    pub fn mods_txt_path(&self) -> PathBuf {
        self.mods.join("mods.txt")
    }
    /// The dedicated server executable; present once SteamCMD finished.
    pub fn server_exe_path(&self) -> PathBuf {
        self.game
            .join("Pal")
            .join("Binaries")
            .join("Win64")
            .join("PalServer-Win64-Shipping-Cmd.exe")
    }

    /// Pre-`game/` directories still sitting at the instance root, paired
    /// with where they belong now. Empty once the instance is migrated.
    pub fn legacy_dirs(&self) -> Vec<(PathBuf, PathBuf)> {
        LEGACY_MOVES
            .iter()
            .map(|(old, new)| (self.root.join(old), self.root.join(new)))
            .filter(|(old, _)| old.is_dir())
            .collect()
    }

    /// Move the pre-`game/` layout into `game/` (rename, same filesystem:
    /// nothing is copied, nothing is deleted). A destination that already
    /// holds files is never overwritten: that source is left where it is
    /// and reported, so a human decides. Returns the directories moved.
    pub fn migrate_legacy_layout(&self) -> anyhow::Result<Vec<String>> {
        let mut moved = Vec::new();
        for (old, new) in self.legacy_dirs() {
            if new.exists() {
                let empty = std::fs::read_dir(&new)
                    .with_context(|| format!("read {}", new.display()))?
                    .next()
                    .is_none();
                if !empty {
                    anyhow::bail!(
                        "both {} and {} hold files; merge them by hand",
                        old.display(),
                        new.display()
                    );
                }
                std::fs::remove_dir(&new)
                    .with_context(|| format!("remove empty {}", new.display()))?;
            }
            if let Some(parent) = new.parent() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("create {}", parent.display()))?;
            }
            std::fs::rename(&old, &new)
                .with_context(|| format!("move {} -> {}", old.display(), new.display()))?;
            moved.push(format!(
                "{} -> {}",
                old.strip_prefix(&self.root).unwrap_or(&old).display(),
                new.strip_prefix(&self.root).unwrap_or(&new).display()
            ));
        }
        Ok(moved)
    }

    /// Create every directory the panel writes to for this instance.
    pub async fn ensure_dirs(&self) -> anyhow::Result<()> {
        // Every directory is created here, as the panel user: docker would
        // otherwise create a missing bind source root-owned on first run.
        for dir in [
            &self.root,
            &self.game,
            &self.config_dir(),
            &self.save_games_dir(),
            &self.mods,
            &self.logicmods,
            &self.nativemods,
            &self.steamapps,
            &self.backups,
            &self.console,
        ] {
            tokio::fs::create_dir_all(dir)
                .await
                .with_context(|| format!("create {}", dir.display()))?;
        }
        Ok(())
    }
}

/// Paths the game container sees (inside the psp-palworld-server image).
pub mod container {
    pub const GAME_ROOT: &str = "/palworld";
    pub const SAVED: &str = "/palworld/Pal/Saved";
    pub const MODS: &str = "/palworld/Pal/Binaries/Win64/Mods";
    pub const LOGICMODS: &str = "/palworld/Pal/Content/Paks/LogicMods";
    pub const NATIVEMODS: &str = "/palworld/nativemods";
    pub const BACKUPS: &str = "/palworld/backups";
}

use anyhow::Context as _;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_derives_every_path_from_the_root() {
        let l = Layout::from_root(Path::new("/srv/op"));
        assert_eq!(l.data_dir, Path::new("/srv/op"));
        assert_eq!(l.logs_dir, Path::new("/srv/op/logs"));
        assert_eq!(l.cache_dir, Path::new("/srv/op/cache"));
    }

    #[test]
    fn instance_paths_mirror_the_raw_server_layout() {
        let p = InstancePaths::new(Path::new("/data"), "pals");
        assert_eq!(p.game, Path::new("/data/instances/pals/game"));
        assert_eq!(p.server, Path::new("/data/instances/pals/game/Pal/Saved"));
        assert_eq!(
            p.mods,
            Path::new("/data/instances/pals/game/Pal/Binaries/Win64/Mods")
        );
        assert_eq!(
            p.logicmods,
            Path::new("/data/instances/pals/game/Pal/Content/Paks/LogicMods")
        );
        assert_eq!(p.nativemods, Path::new("/data/instances/pals/game/nativemods"));
        assert_eq!(
            p.palworld_settings_path(),
            Path::new(
                "/data/instances/pals/game/Pal/Saved/Config/WindowsServer/PalWorldSettings.ini"
            )
        );
        assert_eq!(
            p.save_games_dir(),
            Path::new("/data/instances/pals/game/Pal/Saved/SaveGames")
        );
        assert_eq!(
            p.mods_txt_path(),
            Path::new("/data/instances/pals/game/Pal/Binaries/Win64/Mods/mods.txt")
        );
        assert_eq!(p.console, Path::new("/data/instances/pals/logs/console"));
        assert_eq!(p.steamapps, Path::new("/data/instances/pals/game/steamapps"));
        // Panel state stays outside the game tree.
        assert_eq!(p.backups, Path::new("/data/instances/pals/backups"));
        assert!(!p.settings_path.starts_with(&p.game));
    }

    #[test]
    fn legacy_layout_moves_into_the_game_tree() {
        let dir = tempfile::tempdir().unwrap();
        let p = InstancePaths::new(dir.path(), "x");
        let old_save = p.root.join("server/SaveGames/0/W/Level.sav");
        std::fs::create_dir_all(old_save.parent().unwrap()).unwrap();
        std::fs::write(&old_save, b"world").unwrap();
        std::fs::create_dir_all(p.root.join("mods")).unwrap();
        std::fs::write(p.root.join("mods/mods.txt"), b"A : 1").unwrap();
        std::fs::create_dir_all(p.root.join("steamapps")).unwrap();
        // A fresh-but-empty destination (ensure_dirs ran first) is fine.
        std::fs::create_dir_all(&p.logicmods).unwrap();
        std::fs::create_dir_all(p.root.join("logicmods")).unwrap();
        std::fs::write(p.root.join("logicmods/A.pak"), b"pak").unwrap();
        assert_eq!(p.legacy_dirs().len(), 4);

        let moved = p.migrate_legacy_layout().unwrap();
        assert_eq!(moved.len(), 4);
        assert!(p.legacy_dirs().is_empty());
        assert_eq!(
            std::fs::read(p.save_games_dir().join("0/W/Level.sav")).unwrap(),
            b"world"
        );
        assert_eq!(std::fs::read(p.mods_txt_path()).unwrap(), b"A : 1");
        assert_eq!(std::fs::read(p.logicmods.join("A.pak")).unwrap(), b"pak");
        assert!(p.steamapps.is_dir());
        // Idempotent.
        assert!(p.migrate_legacy_layout().unwrap().is_empty());
    }

    #[test]
    fn legacy_migration_never_overwrites_a_populated_destination() {
        let dir = tempfile::tempdir().unwrap();
        let p = InstancePaths::new(dir.path(), "x");
        std::fs::create_dir_all(p.root.join("server")).unwrap();
        std::fs::write(p.root.join("server/old.txt"), b"old").unwrap();
        std::fs::create_dir_all(&p.server).unwrap();
        std::fs::write(p.server.join("new.txt"), b"new").unwrap();
        assert!(p.migrate_legacy_layout().is_err());
        // Both copies untouched.
        assert!(p.root.join("server/old.txt").is_file());
        assert!(p.server.join("new.txt").is_file());
    }

    #[tokio::test]
    async fn ensure_dirs_creates_the_instance_tree() {
        let dir = tempfile::tempdir().unwrap();
        let p = InstancePaths::new(dir.path(), "x");
        p.ensure_dirs().await.unwrap();
        for d in [
            p.config_dir(),
            p.save_games_dir(),
            p.mods.clone(),
            p.logicmods.clone(),
            p.nativemods.clone(),
            p.steamapps.clone(),
            p.backups.clone(),
            p.console.clone(),
        ] {
            assert!(d.is_dir(), "{} missing", d.display());
        }
    }
}
