//! The runtime configuration model: every setting the panel uses, its
//! defaults derived from one data root, and boot-time directory creation.

use anyhow::Context;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
};

use crate::paths::{self, Layout};

/// Tag of the psp-palworld-server commit the game image is vendored from.
/// See `deploy/palworld/PSP_SOURCE.md` and `scripts/sync-psp.sh`.
pub const PSP_COMMIT: &str = "fa0167a";
/// The game server image the panel builds and runs (one per host, shared by
/// every instance). The `-ue4ss4` suffix marks the vendored tree's UE4SS v4
/// installer (layout normalisation, MemberVariableLayout.ini, version
/// marker, mods.txt preservation); changing the vendored scripts MUST bump
/// the tag so running panels rebuild the game image instead of reusing one
/// baked from the older tree.
pub const DEFAULT_DOCKER_IMAGE: &str = concat!("omnipal-palworld:psp-", "fa0167a", "-ue4ss4");
/// Where the panel image copies the vendored psp-palworld-server tree.
pub const DEFAULT_PSP_DIR: &str = "/opt/psp-palworld-server";

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub app_name: String,
    pub debug: bool,
    pub host: IpAddr,
    pub port: u16,
    pub api_prefix: String,
    pub cors_origins: Vec<String>,
    /// The one data root every persistent file lives under.
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    /// Cache root; defaults to `<data_dir>/cache` unless set explicitly.
    pub cache_dir: PathBuf,
    /// Game server image; built from `psp_dir` when missing.
    pub docker_image: String,
    /// The vendored psp-palworld-server checkout used as the build context.
    pub psp_dir: PathBuf,
    /// Master switch for user-supplied Docker bind mounts (`extra_mounts`).
    /// Off by default: a bind mount is arbitrary host filesystem access.
    pub docker_allow_host_mounts: bool,
    /// Master switch for backup pre/post `command` hooks, which run arbitrary
    /// shell inside the panel container. `send`/`wait`/`comment` hooks keep
    /// working without it.
    pub backup_hooks_enabled: bool,
    /// Headroom reserved for the OS/panel when judging overcommit (MiB).
    pub host_reserve_mb: u64,
    pub ws_heartbeat_interval: u64,
    pub console_max_lines: usize,
    pub console_max_bytes: usize,
    pub console_max_line_bytes: usize,
    pub console_journal_bytes: u64,
    #[serde(skip)]
    pub secret_key: SecretString,
    /// Where the effective configuration came from (diagnostics only).
    #[serde(skip)]
    pub config_source: String,
}

impl Config {
    /// Defaults derived from one data root.
    pub fn for_root(root: &Path) -> Self {
        let layout = Layout::from_root(root);
        Self {
            app_name: "OmniPal".into(),
            debug: false,
            host: "0.0.0.0".parse().expect("literal IP"),
            port: 17754,
            api_prefix: "/api/v1".into(),
            cors_origins: vec![
                "http://localhost:17754".into(),
                "http://localhost:5173".into(),
            ],
            data_dir: layout.data_dir,
            logs_dir: layout.logs_dir,
            cache_dir: layout.cache_dir,
            docker_image: DEFAULT_DOCKER_IMAGE.into(),
            psp_dir: PathBuf::from(DEFAULT_PSP_DIR),
            docker_allow_host_mounts: false,
            backup_hooks_enabled: false,
            host_reserve_mb: 1024,
            ws_heartbeat_interval: 30,
            console_max_lines: 2000,
            console_max_bytes: 16 * 1024 * 1024,
            console_max_line_bytes: 64 * 1024,
            console_journal_bytes: 256 * 1024 * 1024,
            secret_key: SecretString::new(String::new()),
            config_source: "defaults".into(),
        }
    }

    /// Create every panel-level directory. Called once at boot.
    pub async fn ensure_dirs(&self) -> anyhow::Result<()> {
        for dir in [&self.data_dir, &self.logs_dir, &self.cache_dir] {
            tokio::fs::create_dir_all(dir)
                .await
                .with_context(|| format!("create data directory {}", dir.display()))?;
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        let root = paths::default_data_root().unwrap_or_else(|_| PathBuf::from("omnipal-data"));
        Self::for_root(&root)
    }
}
