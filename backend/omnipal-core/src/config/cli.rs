//! Command-line interface definition: every flag the panel binary accepts,
//! including the environment-variable fallbacks clap resolves for each one.

use clap::Parser;
use std::net::IpAddr;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone)]
#[command(version, about = "OmniPal — Palworld dedicated server control panel")]
pub struct Cli {
    /// Explicit configuration file (.toml or legacy .yaml). Overrides the
    /// auto-discovered `<data dir>/config.toml`; the file must exist.
    #[arg(long, env = "OMNI_CONFIG")]
    pub config: Option<PathBuf>,
    #[arg(long, env = "OMNI_HOST")]
    pub host: Option<IpAddr>,
    #[arg(long, env = "OMNI_PORT")]
    pub port: Option<u16>,
    /// The one data root every persistent file lives under (default `/data`
    /// inside a container).
    #[arg(long, env = "DATA_DIR")]
    pub data_dir: Option<PathBuf>,
    #[arg(long, env = "LOGS_DIR")]
    pub logs_dir: Option<PathBuf>,
    /// Cache root (docker build contexts; default `<data dir>/cache`).
    #[arg(long, env = "CACHE_DIR")]
    pub cache_dir: Option<PathBuf>,
    /// Game server image; built from the vendored psp-palworld-server tree
    /// when missing.
    #[arg(long, env = "DOCKER_IMAGE")]
    pub docker_image: Option<String>,
    /// The vendored psp-palworld-server checkout used as the build context.
    #[arg(long, env = "PSP_DIR")]
    pub psp_dir: Option<PathBuf>,
    /// Memory (MiB) kept free for the OS and the panel itself; instance
    /// allocations beyond total − reserve trigger overcommit warnings.
    #[arg(long, env = "HOST_RESERVE_MB")]
    pub host_reserve_mb: Option<u64>,
}
