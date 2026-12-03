//! Palworld dedicated server launch arguments.
//!
//! Every argument here comes from the official documentation
//! (<https://docs.palworldgame.com/settings-and-operation/arguments>) except
//! `-queryport`, which is community-documented and used by
//! psp-palworld-server itself. Settings that live in `PalWorldSettings.ini`
//! (name, password, max players, …) are deliberately NOT arguments — the
//! panel writes the ini instead.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Launch-time configuration. Persisted per instance in
/// `instances.yaml`; applied on the next container start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchFlags {
    /// `-useperfthreads -NoAsyncLoadingThread -UseMultithreadForDS`
    /// (psp's MULTITHREADING). Since Palworld 1.0 the official docs note the
    /// flags may even hurt; psp's Dockerfile defaults to false.
    pub multithreading: bool,
    /// `-NumberOfWorkerThreadsServer=N`; `None` lets psp use every core
    /// (`nproc --all`). Official guidance: CPU thread count minus one.
    pub worker_threads: Option<u32>,
    /// `-publiclobby`: register as a community server (required for console
    /// crossplay joins).
    pub community: bool,
    /// `-publicip=` — advertise a specific address on the community list.
    pub public_ip: Option<String>,
    /// `-publicport=` — advertise a specific port on the community list.
    pub public_port: Option<u16>,
    /// Extra raw arguments appended verbatim (e.g. `-logformat=text`,
    /// `-enable-gamedata-api`, `-NoMods`, `EpicApp=PalServer`).
    pub extra_args: Vec<String>,
}

impl Default for LaunchFlags {
    fn default() -> Self {
        Self {
            multithreading: true,
            worker_threads: None,
            community: false,
            public_ip: None,
            public_port: None,
            extra_args: Vec::new(),
        }
    }
}

impl LaunchFlags {
    /// The argument list appended to
    /// `PalServer-Win64-Shipping-Cmd.exe`, mirroring psp's `start.sh`
    /// `STARTARGS` assembly.
    pub fn args(&self, game_port: u16, query_port: u16, cores: u32) -> Vec<String> {
        let mut args = vec![format!("-port={game_port}")];
        if query_port != 0 {
            args.push(format!("-queryport={query_port}"));
        }
        if self.community {
            args.push("-publiclobby".into());
        }
        if let Some(ip) = self.public_ip.as_deref().filter(|s| !s.trim().is_empty()) {
            args.push(format!("-publicip={}", ip.trim()));
        }
        if let Some(port) = self.public_port {
            args.push(format!("-publicport={port}"));
        }
        if self.multithreading {
            args.push("-useperfthreads".into());
            args.push("-NoAsyncLoadingThread".into());
            args.push("-UseMultithreadForDS".into());
            let threads = self.worker_threads.unwrap_or(cores.max(1));
            args.push(format!("-NumberOfWorkerThreadsServer={threads}"));
        }
        for extra in &self.extra_args {
            let t = extra.trim();
            if !t.is_empty() && !t.contains(char::is_whitespace) {
                args.push(t.to_owned());
            }
        }
        args
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        for extra in &self.extra_args {
            anyhow::ensure!(
                !extra.trim().is_empty() && !extra.trim().contains(char::is_whitespace),
                "extra launch arguments must be single tokens (one argument per entry)"
            );
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "multithreading": self.multithreading,
            "worker_threads": self.worker_threads,
            "community": self.community,
            "public_ip": self.public_ip,
            "public_port": self.public_port,
            "extra_args": self.extra_args,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_args_match_psp_shape() {
        let f = LaunchFlags::default();
        let args = f.args(8211, 27015, 8);
        assert_eq!(
            args,
            [
                "-port=8211",
                "-queryport=27015",
                "-useperfthreads",
                "-NoAsyncLoadingThread",
                "-UseMultithreadForDS",
                "-NumberOfWorkerThreadsServer=8"
            ]
        );
    }

    #[test]
    fn optional_bits_are_omitted_when_off() {
        let f = LaunchFlags {
            multithreading: false,
            ..LaunchFlags::default()
        };
        assert_eq!(f.args(9000, 27015, 16), ["-port=9000", "-queryport=27015"]);
        let f = LaunchFlags {
            community: true,
            public_ip: Some("203.0.113.5".into()),
            public_port: Some(8211),
            worker_threads: Some(4),
            ..LaunchFlags::default()
        };
        let args = f.args(8211, 27015, 8);
        assert!(args.contains(&"-publiclobby".to_string()));
        assert!(args.contains(&"-publicip=203.0.113.5".to_string()));
        assert!(args.contains(&"-publicport=8211".to_string()));
        assert!(args.contains(&"-NumberOfWorkerThreadsServer=4".to_string()));
    }

    #[test]
    fn extra_args_must_be_single_tokens() {
        let f = LaunchFlags {
            extra_args: vec!["-logformat=text".into(), "bad arg".into(), "  ".into()],
            ..LaunchFlags::default()
        };
        assert!(f.validate().is_err());
        let f = LaunchFlags {
            extra_args: vec!["-logformat=text".into(), "EpicApp=PalServer".into()],
            ..LaunchFlags::default()
        };
        assert!(f.validate().is_ok());
        assert!(f.args(1, 2, 1).contains(&"EpicApp=PalServer".to_string()));
    }
}
