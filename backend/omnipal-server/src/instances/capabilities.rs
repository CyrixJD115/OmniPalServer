//! Host capability probing: what this host can actually run. OmniPal is
//! Docker-only, so the only question is whether the Docker CLI + daemon
//! answer.

use crate::docker;

#[derive(Clone, Debug, serde::Serialize)]
pub struct DeployCapabilities {
    /// Docker server version, or `None` when the daemon is unreachable.
    pub docker: Option<String>,
    /// Host OS (linux | windows | macos).
    pub platform: String,
}

impl DeployCapabilities {
    pub fn docker_available(&self) -> bool {
        self.docker.is_some()
    }
}

pub async fn probe_capabilities() -> DeployCapabilities {
    DeployCapabilities {
        docker: docker::available().await,
        platform: std::env::consts::OS.to_owned(),
    }
}
