//! One managed instance: its record plus every service bound to its paths
//! (server manager, REST client, players tracker, whitelist enforcer,
//! backups, and the lifecycle token).

use super::types::InstanceRecord;
use crate::{backups::Backups, palworld::rest::RestClient, server::ServerManager};
use omnipal_core::config::Config;
use omnipal_core::paths::InstancePaths;
use serde_json::{Value, json};
use std::sync::{Arc, RwLock};
use tokio_util::sync::CancellationToken;

/// One managed instance: its record plus every service bound to its paths.
pub struct Instance {
    pub record: RwLock<InstanceRecord>,
    pub config: Arc<Config>,
    pub paths: InstancePaths,
    pub server: ServerManager,
    /// Game REST API client (docker exec into this instance's container).
    pub rest: RestClient,
    /// Join/leave history fed by the REST player list (players.json).
    pub players: crate::players::Players,
    /// Ban ledger (bans.yaml) — the game never lists its bans back.
    pub bans: crate::palworld::bans::BanLedger,
    pub backups: Backups,
    pub token: CancellationToken,
    /// Serializes lifecycle operations (start/stop/install/backup) for this
    /// instance only; other instances are unaffected.
    pub operations: Arc<tokio::sync::Mutex<()>>,
}

impl Instance {
    pub fn record(&self) -> InstanceRecord {
        self.record.read().expect("instance record lock").clone()
    }
    pub fn whitelist_path(&self) -> std::path::PathBuf {
        self.paths.whitelist_path.clone()
    }
    pub fn bans_path(&self) -> std::path::PathBuf {
        self.paths.root.join("bans.yaml")
    }
    /// How each of the instance's ports is reachable: the exposure the
    /// record asks for, with the REST/RCON container ports from the ini.
    pub fn network(&self, record: &InstanceRecord) -> Value {
        let ini = crate::palworld::settings::WorldSettings::parse(
            &std::fs::read_to_string(self.paths.palworld_settings_path()).unwrap_or_default(),
        );
        let docker = record.docker_config();
        let address = |e: super::types::Exposure| match e {
            super::types::Exposure::Internal => Value::Null,
            e => json!(
                e.host_ip(docker.bind_ip.as_deref())
                    .map_or_else(|| "0.0.0.0".to_owned(), |ip| ip.to_string())
            ),
        };
        json!({
            "bind_ip": docker.bind_ip,
            "game": {"expose": docker.game_expose, "host_port": record.port, "container_port": record.port, "address": address(docker.game_expose)},
            "query": {"expose": docker.query_expose, "host_port": record.palworld.query_port, "container_port": record.palworld.query_port, "address": address(docker.query_expose)},
            "rest": {"expose": docker.rest.expose, "host_port": docker.rest.host_port, "container_port": ini.rest_api_port(), "address": address(docker.rest.expose)},
            "rcon": {"expose": docker.rcon.expose, "host_port": docker.rcon.host_port, "container_port": ini.rcon_port(), "address": address(docker.rcon.expose), "enabled": ini.rcon_enabled()},
        })
    }
    /// Summary JSON: identity, runtime state, and configured limits.
    pub fn summary(&self) -> Value {
        let record = self.record();
        let snapshot = self.server.snapshot();
        // Two cheap stat calls: whether the anti-cheat mod is installed, so
        // the UI knows whether to offer its page at all.
        let paldefender = crate::palworld::paldefender::PalDefender::new(&self.paths.win64);
        json!({
            "id": record.id,
            "name": record.name,
            "owner": record.owner,
            "created_at": record.created_at,
            "port": record.port,
            "query_port": record.palworld.query_port,
            "docker": record.docker,
            "network": self.network(&record),
            "resources": {
                "memory_mb": record.resources.memory_mb,
                "cpus": record.resources.cpus,
            },
            "access": record.access,
            "autostart": record.autostart,
            "palworld": record.palworld.to_json(),
            "status": snapshot.status,
            "uptime": snapshot.uptime,
            "pid": snapshot.pid,
            "paldefender": {
                "installed": paldefender.installed(),
                "loadable": paldefender.loadable(),
            },
        })
    }
}
