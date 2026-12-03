//! Construction of a running instance from its record: the launch context
//! and `build_instance`, which wires up every per-instance service (server
//! manager, REST client, players tracker, whitelist enforcer, backups).

use super::consts::DEFAULT_INSTANCE;
use super::helpers::container_name;
use super::instance::Instance;
use super::types::InstanceRecord;
use crate::backups::Backups;
use crate::palworld::{rest::RestClient, whitelist};
use crate::server::{
    Console, GlobalLaunch, LaunchContext, ServerManager, ServerPaths, ServerSettings,
};
use omnipal_core::config::Config;
use omnipal_core::paths::InstancePaths;
use std::sync::{Arc, RwLock};
use tokio_util::sync::CancellationToken;

pub(super) fn launch_context(record: &InstanceRecord, config: &Config) -> LaunchContext {
    let paths = record.paths(&config.data_dir);
    LaunchContext {
        instance_id: record.id.clone(),
        instance_name: record.name.clone(),
        resources: record.resources,
        game_port: record.port,
        query_port: record.palworld.query_port,
        autostart: record.autostart,
        docker: record.docker.clone().unwrap_or_default(),
        palworld: record.palworld.clone(),
        paths,
        global: GlobalLaunch::from_config(config),
    }
}

/// Panel-visible paths for one instance's services. The supervisor persists
/// its settings per instance; console journals live under the instance logs.
pub(super) fn server_paths(paths: &InstancePaths) -> ServerPaths {
    ServerPaths {
        settings_path: paths.settings_path.clone(),
        state_dir: paths.root.clone(),
        journal_root: paths.console.clone(),
    }
}

/// Build every service for one instance from its record.
pub(super) async fn build_instance(
    config: &Arc<Config>,
    record: InstanceRecord,
) -> anyhow::Result<Arc<Instance>> {
    let paths = record.paths(&config.data_dir);
    paths.ensure_dirs().await?;
    // Seed the supervisor settings file once so the file always exists.
    if !paths.settings_path.exists() {
        let _ = tokio::fs::write(
            &paths.settings_path,
            serde_yaml::to_string(&ServerSettings::default())?.as_bytes(),
        )
        .await;
    }
    let token = CancellationToken::new();
    let console = Console::with_journal_root(
        paths.console.clone(),
        config.console_max_lines,
        config.console_max_bytes,
        config.console_journal_bytes,
    );
    let launch = launch_context(&record, config);
    let rest = RestClient::new(&container_name(&record.id));
    let state_dir = paths.root.clone();
    let server = ServerManager::with_paths(
        config.clone(),
        token.clone(),
        server_paths(&paths),
        launch,
        console.clone(),
    )?;
    let players = crate::players::Players::spawn(
        console.clone(),
        &state_dir,
        token.clone(),
        rest.clone(),
        server.state.clone(),
    );
    // The whitelist enforcer reports kicks through the console.
    {
        let console = console.clone();
        whitelist::spawn_enforcer(
            rest.clone(),
            paths.whitelist_path.clone(),
            token.clone(),
            server.state.clone(),
            move |line| {
                // publish_note is async; bridge through a task.
                let console = console.clone();
                tokio::spawn(async move { console.publish_note(line).await });
            },
        );
    }
    let backups = Backups::with_settings_path(
        config.clone(),
        server.clone(),
        rest.clone(),
        token.clone(),
        paths.clone(),
        paths.backup_settings_path.clone(),
    )
    .await?;
    let instance = Arc::new(Instance {
        record: RwLock::new(record),
        config: config.clone(),
        paths,
        server,
        rest,
        players,
        bans: crate::palworld::bans::BanLedger::load(&load_bans_path(&state_dir)),
        backups,
        token,
        operations: Arc::new(tokio::sync::Mutex::new(())),
    });
    // A container with a restart policy keeps running across panel restarts;
    // reconnect console and monitoring instead of reporting it stopped.
    match instance.server.adopt_if_active().await {
        Ok(message) if message.starts_with("Adopted") => {
            tracing::info!(instance = %instance.record().id, "{message}")
        }
        Ok(_) => {}
        Err(e) => tracing::debug!(%e, "container adoption skipped"),
    }
    Ok(instance)
}

fn load_bans_path(state_dir: &std::path::Path) -> std::path::PathBuf {
    state_dir.join("bans.yaml")
}

/// The default instance keeps the DEFAULT_INSTANCE id; create_record is the
/// one place that assembles a fresh record so callers cannot forget fields.
pub fn create_record(
    id: String,
    name: String,
    owner: String,
    game_port: u16,
    palworld: super::types::PalworldInstanceConfig,
) -> InstanceRecord {
    InstanceRecord {
        id,
        name,
        owner,
        created_at: chrono::Utc::now().to_rfc3339(),
        port: game_port,
        docker: None,
        resources: super::types::ResourcePolicy::default(),
        palworld,
        access: vec![],
        autostart: false,
    }
}

/// The id the first instance gets when the registry is created.
pub fn default_record(owner: String, game_port: u16) -> InstanceRecord {
    create_record(
        DEFAULT_INSTANCE.to_owned(),
        "Default Server".into(),
        owner,
        game_port,
        super::types::PalworldInstanceConfig::default(),
    )
}
