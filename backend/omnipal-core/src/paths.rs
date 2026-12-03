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
//!     ├── server/        # == /palworld/Pal/Saved   (config + save games)
//!     ├── mods/          # == /palworld/Pal/Binaries/Win64/Mods   (UE4SS)
//!     ├── logicmods/     # == /palworld/Pal/Content/Paks/LogicMods (.pak)
//!     ├── nativemods/    # == /palworld/nativemods  (native/proxy DLL mods)
//!     ├── backups/       # panel-made archives
//!     ├── server_settings.yaml, backup_settings.yaml, whitelist.yaml, players.json
//!     └── console/       # console journal
//! ```
//!
//! The game binaries themselves (SteamCMD download, Proton prefix, UE4SS
//! runtime) live in a per-instance Docker named volume owned by the
//! psp-palworld-server container; the panel only mounts the four directories
//! above, exactly like that project's own `docker-compose.yml`.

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

impl InstancePaths {
    pub fn new(data_dir: &Path, id: &str) -> Self {
        let root = data_dir.join("instances").join(id);
        let logs = root.join("logs");
        Self {
            server: root.join("server"),
            mods: root.join("mods"),
            logicmods: root.join("logicmods"),
            nativemods: root.join("nativemods"),
            backups: root.join("backups"),
            console: logs.join("console"),
            settings_path: root.join("server_settings.yaml"),
            backup_settings_path: root.join("backup_settings.yaml"),
            whitelist_path: root.join("whitelist.yaml"),
            players_path: root.join("players.json"),
            steamapps: root.join("steamapps"),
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

    /// Create every directory the panel writes to for this instance.
    pub async fn ensure_dirs(&self) -> anyhow::Result<()> {
        for dir in [
            &self.root,
            &self.config_dir(),
            &self.save_games_dir(),
            &self.mods,
            &self.logicmods,
            &self.nativemods,
            &self.backups,
            &self.console,
            // Bind-mount source for /palworld/steamapps (the Steam install
            // manifest the panel reads for build ids); docker would otherwise
            // create it root-owned on first run.
            &self.root.join("steamapps"),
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
    fn instance_paths_match_the_psp_container_mounts() {
        let p = InstancePaths::new(Path::new("/data"), "pals");
        assert_eq!(p.server, Path::new("/data/instances/pals/server"));
        assert_eq!(p.mods, Path::new("/data/instances/pals/mods"));
        assert_eq!(p.logicmods, Path::new("/data/instances/pals/logicmods"));
        assert_eq!(p.nativemods, Path::new("/data/instances/pals/nativemods"));
        assert_eq!(
            p.palworld_settings_path(),
            Path::new("/data/instances/pals/server/Config/WindowsServer/PalWorldSettings.ini")
        );
        assert_eq!(
            p.mods_txt_path(),
            Path::new("/data/instances/pals/mods/mods.txt")
        );
        assert_eq!(p.console, Path::new("/data/instances/pals/logs/console"));
        assert_eq!(p.steamapps, Path::new("/data/instances/pals/steamapps"));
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
            p.backups.clone(),
            p.console.clone(),
        ] {
            assert!(d.is_dir(), "{} missing", d.display());
        }
    }
}
