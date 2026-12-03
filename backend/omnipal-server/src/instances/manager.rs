//! The instance registry: `InstanceManager` owns every instance, persists
//! `instances.yaml`, and performs create/configure/remove under a single
//! write lock (quota, id, and port checks all run inside that lock).

use super::builder::{build_instance, default_record, launch_context};
use super::capabilities::DeployCapabilities;
use super::capabilities::probe_capabilities;
use super::consts::DEFAULT_INSTANCE;
use super::helpers::container_name;
use super::ports::{
    DEFAULT_GAME_PORT, DEFAULT_QUERY_PORT, ensure_instance_port, legacy_port, port_bindable,
    ports_overlap,
};
use super::types::InstanceRecord;
use crate::palworld::{engine::EngineIni, settings::WorldSettings};
use crate::server::Status;
use anyhow::{Context, bail};
use omnipal_core::files::{atomic_write, atomic_write_shared};
use omnipal_core::{config::Config, paths::InstancePaths};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::RwLock as AsyncRwLock;

/// Two instances collide when any of their ports (game, query) are equal or
/// adjacent to any of the other's.
fn claims_overlap(a_game: u16, a_query: u16, b_game: u16, b_query: u16) -> bool {
    [
        (a_game, b_game),
        (a_game, b_query),
        (a_query, b_game),
        (a_query, b_query),
    ]
    .iter()
    .any(|(x, y)| ports_overlap(*x, *y))
}

/// Seed the files a fresh instance needs: psp-default world settings with a
/// generated REST admin password, psp-default Engine.ini, an empty whitelist.
async fn seed_instance_files(record: &InstanceRecord, paths: &InstancePaths) -> anyhow::Result<()> {
    paths.ensure_dirs().await?;
    let ini = paths.palworld_settings_path();
    if !tokio::fs::try_exists(&ini).await.unwrap_or(false) {
        let doc = WorldSettings::seed(
            &record.name,
            &crate::server::generated_admin_password(),
            32,
            record.port,
        );
        atomic_write_shared(&ini, doc.to_ini_text().as_bytes()).await?;
    }
    let engine = paths.engine_ini_path();
    if !tokio::fs::try_exists(&engine).await.unwrap_or(false) {
        atomic_write_shared(&engine, EngineIni::defaults().to_text().as_bytes()).await?;
    }
    let whitelist = paths.whitelist_path.clone();
    if !tokio::fs::try_exists(&whitelist).await.unwrap_or(false) {
        crate::palworld::whitelist::Whitelist::default()
            .save(&whitelist)
            .await?;
    }
    let steamapps = paths.root.join("steamapps");
    tokio::fs::create_dir_all(&steamapps).await?;
    Ok(())
}

/// Owns every instance, persists `instances.yaml`, and creates/removes
/// instances under a single write lock (quota checks run inside that lock).
pub struct InstanceManager {
    config: Arc<Config>,
    instances: AsyncRwLock<BTreeMap<String, Arc<super::instance::Instance>>>,
    capabilities: DeployCapabilities,
}

impl InstanceManager {
    pub async fn new(config: Arc<Config>, default_owner: String) -> anyhow::Result<Self> {
        let capabilities = probe_capabilities().await;
        if capabilities.docker.is_none() {
            tracing::warn!(
                "Docker is not reachable from the panel container — is /var/run/docker.sock mounted? \
                 Instances can be configured but not started."
            );
        }
        let registry = config.data_dir.join("instances.yaml");
        let mut records: BTreeMap<String, InstanceRecord> =
            match tokio::fs::read_to_string(&registry).await {
                Ok(text) => serde_yaml::from_str(&text)
                    .with_context(|| format!("invalid {}", registry.display()))?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
                Err(e) => return Err(e.into()),
            };
        let mut changed = false;
        // Migrate legacy view/manage access levels onto catalog roles.
        for record in records.values_mut() {
            if record.access.iter().any(|a| a.level.is_some()) {
                *record = record.clone().normalized();
                changed = true;
            }
        }
        if !records.contains_key(DEFAULT_INSTANCE) {
            let port = legacy_port(&config).await;
            records.insert(DEFAULT_INSTANCE.into(), default_record(default_owner, port));
            changed = true;
        }
        // Seed files before services come up (the supervisor reads the ini).
        for record in records.values() {
            seed_instance_files(record, &record.paths(&config.data_dir)).await?;
        }
        let mut instances = BTreeMap::new();
        for (id, record) in records {
            instances.insert(id, build_instance(&config, record).await?);
        }
        let manager = Self {
            config,
            instances: AsyncRwLock::new(instances),
            capabilities,
        };
        if changed {
            manager.save().await?;
        }
        // Autostart instances once everything is wired.
        for instance in manager.list().await {
            if instance.record().autostart && instance.server.snapshot().status == Status::Stopped {
                let id = instance.record().id;
                tracing::info!(instance = %id, "autostart");
                if let Err(e) = instance.server.action("start").await {
                    tracing::error!(instance = %id, error = %e, "autostart failed");
                }
            }
        }
        Ok(manager)
    }

    pub fn capabilities(&self) -> &DeployCapabilities {
        &self.capabilities
    }

    async fn save(&self) -> anyhow::Result<()> {
        let instances = self.instances.read().await;
        let records: BTreeMap<String, InstanceRecord> = instances
            .iter()
            .map(|(id, i)| (id.clone(), i.record()))
            .collect();
        atomic_write(
            &self.config.data_dir.join("instances.yaml"),
            serde_yaml::to_string(&records)?.as_bytes(),
        )
        .await
    }

    /// Rewrite a renamed role across every instance's access entries so
    /// memberships survive role renames.
    pub async fn rename_access_role(&self, from: &str, to: &str) -> anyhow::Result<()> {
        let mut instances = self.instances.write().await;
        let mut changed = false;
        for inst in instances.values_mut() {
            let mut record = inst.record.read().expect("instance record lock").clone();
            let mut touched = false;
            for entry in record.access.iter_mut() {
                for role in entry.roles.iter_mut() {
                    if role == from {
                        *role = to.to_string();
                        touched = true;
                    }
                }
            }
            if touched {
                *inst.record.write().expect("instance record lock") = record;
                changed = true;
            }
        }
        drop(instances);
        if changed {
            self.save().await?;
        }
        Ok(())
    }

    /// Remove a deleted role from every instance access entry; entries left
    /// without roles grant nothing and are dropped.
    pub async fn strip_access_role(&self, name: &str) -> anyhow::Result<()> {
        let mut instances = self.instances.write().await;
        let mut changed = false;
        for inst in instances.values_mut() {
            let mut record = inst.record.read().expect("instance record lock").clone();
            let before = record.access.len();
            for entry in record.access.iter_mut() {
                entry.roles.retain(|r| r != name);
            }
            record.access.retain(|a| !a.roles.is_empty());
            if record.access.len() != before || record.access.iter().any(|a| a.user.is_empty()) {
                *inst.record.write().expect("instance record lock") = record;
                changed = true;
            }
        }
        drop(instances);
        if changed {
            self.save().await?;
        }
        Ok(())
    }

    /// Snapshot of every record, for quota sums and listings.
    pub async fn records(&self) -> Vec<InstanceRecord> {
        self.instances
            .read()
            .await
            .values()
            .map(|i| i.record())
            .collect()
    }

    pub async fn get(&self, id: &str) -> Option<Arc<super::instance::Instance>> {
        self.instances.read().await.get(id).cloned()
    }

    pub async fn list(&self) -> Vec<Arc<super::instance::Instance>> {
        self.instances.read().await.values().cloned().collect()
    }

    /// Check that no other instance claims `game`/`query` and the OS can bind
    /// the game port. Takes a record snapshot so callers can hold the manager
    /// write lock.
    async fn ensure_port_free(
        &self,
        game: u16,
        query: u16,
        ignore: Option<&str>,
        records: &[InstanceRecord],
    ) -> anyhow::Result<()> {
        for record in records {
            if Some(record.id.as_str()) != ignore
                && claims_overlap(game, query, record.port, record.palworld.query_port)
            {
                bail!(
                    "ports {game}/{query} collide with instance '{}' ({}#{})",
                    record.id,
                    record.port,
                    record.palworld.query_port
                );
            }
        }
        // The game port must be bindable on the host (published ports bind
        // through the daemon, which reports failures at `docker run`).
        anyhow::ensure!(
            port_bindable(game).await,
            "UDP port {game} is not available on this host"
        );
        Ok(())
    }

    /// Auto-allocate the lowest free game port at or above 8211 that does
    /// not collide with any instance's game/query ports.
    async fn next_port(&self) -> u16 {
        let taken: Vec<(u16, u16)> = self
            .instances
            .read()
            .await
            .values()
            .map(|i| {
                let r = i.record();
                (r.port, r.palworld.query_port)
            })
            .collect();
        for port in 8211u16..=65500 {
            let free = taken
                .iter()
                .all(|(g, q)| !claims_overlap(port, port + 1, *g, *q));
            if free && port_bindable(port).await {
                return port;
            }
        }
        8211
    }

    /// Create an instance. `quota_check` runs while the write lock is held so
    /// concurrent creates cannot both pass the same quota.
    pub async fn create(
        &self,
        mut record: InstanceRecord,
        quota_check: impl FnOnce(&[InstanceRecord]) -> anyhow::Result<()>,
    ) -> anyhow::Result<Arc<super::instance::Instance>> {
        record.resources.validate()?;
        if let Some(docker) = &record.docker {
            docker.validate()?;
        }
        record.palworld.validate()?;
        if self.capabilities.docker.is_none() {
            tracing::warn!("creating an instance without a reachable Docker daemon");
        }
        if record.port == 0 {
            record.port = self.next_port().await;
        }
        if record.palworld.query_port == 0
            || (record.palworld.query_port == DEFAULT_QUERY_PORT
                && record.port != DEFAULT_GAME_PORT)
        {
            // Unset, or the stock pair carried over onto a moved game port:
            // derive the query port so a non-default game port never collides
            // with another instance's 27015.
            record.palworld.query_port = super::ports::query_port_for(record.port);
        }
        let mut instances = self.instances.write().await;
        // Quota, id, and port checks all run under the write lock (snapshots,
        // never re-locking) so concurrent creates cannot race past them.
        if instances.contains_key(&record.id) {
            bail!("instance id '{}' already exists", record.id);
        }
        let snapshot: Vec<InstanceRecord> = instances.values().map(|i| i.record()).collect();
        quota_check(&snapshot)?;
        self.ensure_port_free(record.port, record.palworld.query_port, None, &snapshot)
            .await?;
        let paths = record.paths(&self.config.data_dir);
        seed_instance_files(&record, &paths).await?;
        let instance = build_instance(&self.config, record.clone()).await?;
        instances.insert(record.id.clone(), instance.clone());
        drop(instances);
        self.save().await?;
        Ok(instance)
    }

    /// Apply an updated record. Changes to resources, ports, or the game
    /// configuration are rejected while the instance runs because they only
    /// apply at the next container start.
    pub async fn configure(
        &self,
        id: &str,
        next: InstanceRecord,
        quota_check: impl FnOnce(&[InstanceRecord]) -> anyhow::Result<()>,
    ) -> anyhow::Result<Arc<super::instance::Instance>> {
        next.resources.validate()?;
        if let Some(docker) = &next.docker {
            docker.validate()?;
        }
        next.palworld.validate()?;
        let instance = self
            .get(id)
            .await
            .ok_or_else(|| anyhow::anyhow!("instance '{id}' not found"))?;
        let current = instance.record();
        if next.id != current.id || next.owner != current.owner {
            bail!("instance id and owner cannot change");
        }
        let live = !matches!(
            instance.server.snapshot().status,
            Status::Stopped | Status::Crashed
        );
        let relaunch_changed = next.docker != current.docker
            || next.resources != current.resources
            || next.port != current.port
            || next.palworld != current.palworld;
        if live && relaunch_changed {
            bail!(
                "stop the instance before changing its container, ports, or Palworld configuration"
            );
        }
        {
            let instances = self.instances.write().await;
            // Quota and port checks run under the write lock against the
            // projected post-change record set, so two concurrent edits cannot
            // both pass with the same port.
            let projected: Vec<InstanceRecord> = instances
                .values()
                .map(|i| {
                    let record = i.record();
                    if record.id == next.id {
                        next.clone()
                    } else {
                        record
                    }
                })
                .collect();
            quota_check(&projected)?;
            if next.port != current.port || next.palworld.query_port != current.palworld.query_port
            {
                self.ensure_port_free(next.port, next.palworld.query_port, Some(id), &projected)
                    .await?;
            }
            *instance.record.write().expect("instance record lock") = next.clone();
            instance
                .server
                .set_launch(launch_context(&next, &self.config));
            if next.port != current.port {
                ensure_instance_port(&instance.paths, next.port).await;
            }
        }
        self.save().await?;
        Ok(instance)
    }

    /// Stop and remove an instance. `delete_data` also removes its server
    /// files, backups, logs, and the game-files volume; the primary
    /// `default` instance is permanent.
    pub async fn remove(&self, id: &str, delete_data: bool) -> anyhow::Result<()> {
        if id == DEFAULT_INSTANCE {
            bail!("the default instance cannot be deleted");
        }
        let instance = self
            .get(id)
            .await
            .ok_or_else(|| anyhow::anyhow!("instance '{id}' not found"))?;
        if instance.server.snapshot().status != Status::Stopped {
            let _ = instance.server.action("kill").await;
        }
        let _ = instance.server.shutdown().await;
        let container = container_name(id);
        crate::docker::rm(&container).await;
        instance.token.cancel();
        let removed = {
            let mut instances = self.instances.write().await;
            instances.remove(id)
        };
        if removed.is_some() {
            self.save().await?;
        }
        if delete_data {
            let root = &instance.paths.root;
            if root.starts_with(&self.config.data_dir)
                && let Err(e) = tokio::fs::remove_dir_all(root).await
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%e, dir = %root.display(), "instance data cleanup failed");
            }
            crate::docker::remove_volume(&crate::docker::game_volume(id)).await;
        }
        Ok(())
    }

    /// Detach from every instance's container (panel shutdown; the restart
    /// policy keeps them running).
    pub async fn shutdown_all(&self) {
        let instances = self.list().await;
        for instance in instances {
            let _ = instance.server.shutdown().await;
            instance.token.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_claims_overlap_on_any_pair() {
        assert!(claims_overlap(8211, 27015, 8211, 27015));
        assert!(claims_overlap(8211, 27015, 8212, 27016));
        assert!(!claims_overlap(8211, 27015, 8300, 27020));
        // A query port landing on another game port collides.
        assert!(claims_overlap(8211, 8301, 8300, 27016));
    }
}
