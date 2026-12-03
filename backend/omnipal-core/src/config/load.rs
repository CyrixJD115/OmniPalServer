//! Configuration loading: auto-discovery of the config file and the layered
//! `Config::load` pipeline that resolves the data root (CLI → env →
//! container/XDG default), merges defaults → config file → environment →
//! CLI, and validates the result.

use anyhow::{Context, ensure};
use std::path::PathBuf;

use super::cli::Cli;
use super::file::{apply_file, parse_file};
use super::model::Config;

impl Config {
    /// Load configuration from defaults, an optional config file, the
    /// environment, and finally CLI flags.
    pub fn load(cli: Cli) -> anyhow::Result<Self> {
        let mut cache_dir_explicit = false;
        // Step 1: the data root. CLI flag → environment → default. A relative
        // path is resolved against the working directory once, here, so every
        // later use is absolute.
        let root = match cli.data_dir.clone() {
            Some(p) => absolute(p)?,
            None => crate::paths::default_data_root()?,
        };
        let mut c = Self::for_root(&root);
        // Step 2: the config file. An explicit `--config` must exist;
        // otherwise `<data root>/config.toml` is used when present. A file
        // can never relocate the root it was discovered in (see FileConfig).
        let file = match cli.config.clone() {
            Some(p) => {
                let p = absolute(p)?;
                ensure!(p.is_file(), "config file {} does not exist", p.display());
                Some(p)
            }
            None => {
                let candidate = root.join("config.toml");
                candidate.is_file().then_some(candidate)
            }
        };
        let file_config = file.as_ref().map(|p| parse_file(p)).transpose()?;
        if let Some(path) = &file {
            c.config_source = path.display().to_string();
        }
        if let Some(f) = file_config {
            apply_file(&mut c, f, &mut cache_dir_explicit);
        }
        macro_rules! setting {
            ($name:literal, $field:ident) => {
                if let Ok(v) = std::env::var($name) {
                    c.$field = v.parse().with_context(|| format!("invalid {}", $name))?;
                }
            };
        }
        setting!("DEBUG", debug);
        setting!("WS_HEARTBEAT_INTERVAL", ws_heartbeat_interval);
        setting!("CONSOLE_MAX_LINES", console_max_lines);
        setting!("CONSOLE_MAX_BYTES", console_max_bytes);
        setting!("CONSOLE_MAX_LINE_BYTES", console_max_line_bytes);
        setting!("CONSOLE_JOURNAL_BYTES", console_journal_bytes);
        fn env_flag(name: &str) -> anyhow::Result<bool> {
            match std::env::var(name).map(|v| v.trim().to_ascii_lowercase()) {
                Ok(v) if matches!(v.as_str(), "1" | "true" | "yes" | "on") => Ok(true),
                Ok(v) if matches!(v.as_str(), "0" | "false" | "no" | "off" | "") => Ok(false),
                Ok(v) => anyhow::bail!("{name} must be a boolean (got '{v}')"),
                Err(_) => Ok(false),
            }
        }
        c.docker_allow_host_mounts = env_flag("DOCKER_ALLOW_HOST_MOUNTS")?;
        c.backup_hooks_enabled = env_flag("BACKUP_HOOKS_ENABLED")?;
        if let Ok(v) = std::env::var("CORS_ORIGINS") {
            c.cors_origins = if v.starts_with('[') {
                serde_json::from_str(&v)?
            } else {
                v.split(',').map(|s| s.trim().to_owned()).collect()
            };
        }
        if std::env::var_os("CACHE_DIR").is_some() {
            cache_dir_explicit = true;
        }
        if let Some(v) = cli.host {
            c.host = v;
        }
        if let Some(v) = cli.port {
            c.port = v;
        }
        if let Some(v) = cli.logs_dir {
            c.logs_dir = absolute(v)?;
        }
        if let Some(v) = cli.cache_dir {
            c.cache_dir = absolute(v)?;
            cache_dir_explicit = true;
        }
        if let Some(v) = cli.docker_image {
            c.docker_image = v;
        }
        if let Some(v) = cli.psp_dir {
            c.psp_dir = absolute(v)?;
        }
        if let Some(v) = cli.host_reserve_mb {
            c.host_reserve_mb = v;
        }
        // The cache root follows the data dir unless it was set explicitly,
        // so relocating data never leaves the cache behind.
        if !cache_dir_explicit {
            c.cache_dir = c.data_dir.join("cache");
        }
        c.secret_key = std::env::var("SECRET_KEY").unwrap_or_default().into();
        ensure!(
            c.console_max_lines > 0 && c.ws_heartbeat_interval > 0,
            "capacities and heartbeat must be positive"
        );
        ensure!(
            c.console_max_line_bytes >= 1024 && c.console_max_bytes >= c.console_max_line_bytes,
            "console byte limits are too small"
        );
        ensure!(
            c.console_journal_bytes >= 4 * 1024 * 1024,
            "console journal must have at least 4 MiB"
        );
        ensure!(
            c.api_prefix.starts_with('/') && !c.api_prefix.ends_with('/'),
            "api_prefix must start with / and have no trailing slash"
        );
        ensure!(
            !c.docker_image.trim().is_empty() && !c.docker_image.chars().any(char::is_whitespace),
            "docker_image must be a single non-empty image reference"
        );
        Ok(c)
    }
}

fn absolute(p: PathBuf) -> anyhow::Result<PathBuf> {
    if p.is_absolute() {
        return Ok(p);
    }
    let joined = std::env::current_dir()?.join(&p);
    // A path that does not exist yet (a fresh data root) keeps its joined
    // form; an existing one is canonicalized so later comparisons hold.
    let resolved = joined.canonicalize().unwrap_or(joined);
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn cli() -> Cli {
        Cli {
            config: None,
            host: None,
            port: None,
            data_dir: None,
            logs_dir: None,
            cache_dir: None,
            docker_image: None,
            psp_dir: None,
            host_reserve_mb: None,
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn isolated(cli: &Cli) -> anyhow::Result<Config> {
        // The DATA_DIR / CACHE_DIR environment variables would leak between
        // tests; this suite only relies on flags and files.
        Config::load(cli.clone())
    }

    #[test]
    fn defaults_use_the_given_root() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cli();
        c.data_dir = Some(dir.path().join("root"));
        let config = isolated(&c).unwrap();
        assert_eq!(config.app_name, "OmniPal");
        assert_eq!(config.port, 17754);
        assert_eq!(config.config_source, "defaults");
        assert_eq!(config.data_dir, dir.path().join("root"));
        assert_eq!(config.logs_dir, dir.path().join("root/logs"));
        assert_eq!(config.cache_dir, dir.path().join("root/cache"));
        assert_eq!(
            config.docker_image,
            super::super::model::DEFAULT_DOCKER_IMAGE
        );
        assert_eq!(config.psp_dir, PathBuf::from("/opt/psp-palworld-server"));
        assert!(!config.docker_allow_host_mounts);
        assert!(!config.backup_hooks_enabled);
    }

    #[test]
    fn discovered_config_in_the_data_root_applies() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(
            &root.join("config.toml"),
            "port = 18001\ndocker_image = \"omnipal-palworld:test\"\n",
        );
        let mut c = cli();
        c.data_dir = Some(root.clone());
        let config = isolated(&c).unwrap();
        assert_eq!(config.port, 18001);
        assert_eq!(config.docker_image, "omnipal-palworld:test");
        assert!(config.config_source.ends_with("config.toml"));
    }

    #[test]
    fn cli_overrides_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(&root.join("config.toml"), "port = 18001\n");
        let mut c = cli();
        c.data_dir = Some(root);
        c.port = Some(12345);
        let config = isolated(&c).unwrap();
        assert_eq!(config.port, 12345);
    }

    #[test]
    fn explicit_config_missing_fails() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cli();
        c.data_dir = Some(dir.path().join("root"));
        c.config = Some(dir.path().join("nope.toml"));
        assert!(isolated(&c).is_err());
    }

    #[test]
    fn unknown_config_key_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(
            &root.join("config.toml"),
            "port = 18111\nnonsense_key = 1\n",
        );
        let mut c = cli();
        c.data_dir = Some(root);
        assert!(isolated(&c).is_err());
    }

    #[test]
    fn data_dir_cannot_be_set_from_the_config_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        write(&root.join("config.toml"), "data_dir = \"/elsewhere\"\n");
        let mut c = cli();
        c.data_dir = Some(root.clone());
        let err = isolated(&c)
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(!err.is_empty(), "data_dir must be rejected in config files");
    }

    #[test]
    fn unsupported_config_extension_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let path = root.join("config.json");
        write(&path, "{}");
        let mut c = cli();
        c.data_dir = Some(root);
        c.config = Some(path);
        assert!(
            isolated(&c)
                .err()
                .unwrap()
                .to_string()
                .contains("unsupported config format")
        );
    }

    #[tokio::test]
    async fn ensure_dirs_creates_the_layout() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::for_root(&dir.path().join("root"));
        config.ensure_dirs().await.unwrap();
        for d in [&config.data_dir, &config.logs_dir, &config.cache_dir] {
            assert!(d.is_dir(), "{} missing", d.display());
        }
    }
}
