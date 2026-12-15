//! The instance registry: `InstanceManager` owns every instance, persists
//! `instances.yaml`, and performs create/configure/remove under a single
//! write lock (quota, id, and port checks all run inside that lock).

use super::builder::{build_instance, create_record, launch_context};
use super::capabilities::DeployCapabilities;
use super::capabilities::probe_capabilities;
use super::helpers::container_name;
use super::hostports::{HostPorts, Wanted};
use super::ports::{ensure_instance_port, port_bindable, ports_overlap};
use super::types::{HostPublish, InstanceRecord, PortProto};
use crate::palworld::{engine::EngineIni, settings::WorldSettings};
use crate::server::Status;
use anyhow::{Context, bail};
use omnipal_core::files::{atomic_write, atomic_write_shared};
use omnipal_core::{config::Config, paths::InstancePaths};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::RwLock as AsyncRwLock;

type HostPort = (u16, PortProto);

/// The first of `theirs` that one of `ours` lands on. Ports collide only on
/// the same protocol: a TCP REST port and a UDP game port with the same
/// number are two different ports. Neighbours are not reserved.
fn first_conflict(ours: &[HostPort], theirs: &[HostPort]) -> Option<HostPort> {
    theirs.iter().copied().find(|(port, proto)| {
        ours.iter()
            .any(|(p, q)| q == proto && ports_overlap(*p, *port))
    })
}

/// Every host port an instance publishes, plus whether it holds them now.
/// Stopped/crashed containers hold nothing: their ports may be claimed by
/// another instance (starting both later fails at `docker run` with
/// Docker's own bind error — explicit and recoverable).
#[derive(Clone)]
struct PortClaims {
    ports: Vec<HostPort>,
    live: bool,
}

impl PortClaims {
    fn of(record: &InstanceRecord, live: bool) -> Self {
        Self {
            ports: record.host_ports(),
            live,
        }
    }
    fn conflict(&self, ours: &[HostPort]) -> Option<HostPort> {
        if self.live {
            first_conflict(ours, &self.ports)
        } else {
            None
        }
    }
}

/// Does this instance's container hold host ports right now?
fn is_live(instance: &super::instance::Instance) -> bool {
    instance.server.snapshot().status.is_live()
}

/// (record, claims) snapshot of the current registry.
fn claim_snapshot(
    instances: &BTreeMap<String, Arc<super::instance::Instance>>,
) -> Vec<(InstanceRecord, PortClaims)> {
    instances
        .values()
        .map(|i| {
            let record = i.record();
            let claims = PortClaims::of(&record, is_live(i));
            (record, claims)
        })
        .collect()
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
    } else {
        // Upgrade older seeds: instances created before the content-paths
        // fix have an Engine.ini without [Core.System].
        let text = tokio::fs::read_to_string(&engine).await.unwrap_or_default();
        if !text.to_ascii_lowercase().contains("[core.system]") {
            let doc = EngineIni::parse(&text);
            atomic_write_shared(&engine, doc.to_text().as_bytes()).await?;
        }
    }
    let whitelist = paths.whitelist_path.clone();
    if !tokio::fs::try_exists(&whitelist).await.unwrap_or(false) {
        crate::palworld::whitelist::Whitelist::default()
            .save(&whitelist)
            .await?;
    }
    Ok(())
}

/// Owns every instance, persists `instances.yaml`, and creates/removes
/// instances under a single write lock (quota checks run inside that lock).
pub struct InstanceManager {
    config: Arc<Config>,
    instances: AsyncRwLock<BTreeMap<String, Arc<super::instance::Instance>>>,
    capabilities: DeployCapabilities,
    /// A throwaway handle for panel-level routes on an empty registry (see
    /// [`InstanceManager::panel_fallback`]). Built at most once per boot.
    panel_fallback: AsyncRwLock<Option<Arc<super::instance::Instance>>>,
}

impl InstanceManager {
    pub async fn new(config: Arc<Config>) -> anyhow::Result<Self> {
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
        // No instance is ever seeded: the registry starts empty and the
        // operator creates exactly the servers they need. Pre-existing
        // installs keep whatever they have — every record (including the
        // legacy `default`) is now an ordinary, deletable instance.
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
            panel_fallback: AsyncRwLock::new(None),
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

    /// The first registered instance (id order), when any exists.
    pub async fn first(&self) -> Option<Arc<super::instance::Instance>> {
        self.instances.read().await.values().next().cloned()
    }

    pub async fn list(&self) -> Vec<Arc<super::instance::Instance>> {
        self.instances.read().await.values().cloned().collect()
    }

    /// A throwaway instance handle for panel-level routes on an EMPTY
    /// registry: the dispatcher's signature wants an instance, but panel
    /// endpoints (auth, roles, audit, the instance registry itself…) never
    /// touch it. The fallback is never persisted, never listed, and never
    /// resolvable by id, so the registry stays genuinely empty until the
    /// operator creates their first server. Its dirs do land on disk when
    /// the handle is built (`instances/panel-fallback/`) — a harmless
    /// remnant next to the real instances that follow.
    pub async fn panel_fallback(&self) -> anyhow::Result<Arc<super::instance::Instance>> {
        let mut cached = self.panel_fallback.write().await;
        if let Some(instance) = cached.as_ref() {
            return Ok(instance.clone());
        }
        let record = create_record(
            "panel-fallback".into(),
            "Panel".into(),
            String::new(),
            0,
            Default::default(),
        );
        let instance = build_instance(&self.config, record).await?;
        *cached = Some(instance.clone());
        Ok(instance)
    }

    /// Check that no LIVE instance claims any host port `record` publishes
    /// (game, query, REST/RCON when exposed, extras), and that nothing on
    /// the host — another container, the panel, any program — holds the
    /// ports in `probe` right now. The host view comes from Docker and the
    /// host's own socket tables, so it holds when the panel itself runs in
    /// a container. Takes (record, claims) pairs so callers can hold the
    /// manager write lock.
    async fn ensure_port_free(
        &self,
        record: &InstanceRecord,
        probe: &[HostPublish],
        claims: &[(InstanceRecord, PortClaims)],
    ) -> anyhow::Result<()> {
        record.validate_ports()?;
        let ours = record.host_ports();
        for (other, claims) in claims {
            if other.id == record.id {
                continue;
            }
            if let Some((taken, proto)) = claims.conflict(&ours) {
                bail!(
                    "port {taken}/{} is already published by instance '{}' (game {}, query {}{}); \
                     every host port an instance publishes must differ from every other \
                     running instance's",
                    proto.as_str(),
                    other.id,
                    other.port,
                    other.palworld.query_port,
                    if claims.ports.len() > 2 {
                        ", plus its other published ports"
                    } else {
                        ""
                    },
                );
            }
        }
        if probe.is_empty() {
            return Ok(());
        }
        // Published ports bind through the daemon, which reports failures
        // only at `docker run`; check them now for an early, clear error.
        let wanted: Vec<Wanted> = probe
            .iter()
            .map(|p| Wanted {
                ip: p.ip,
                port: p.host,
                proto: p.proto,
                label: p.label.to_owned(),
            })
            .collect();
        HostPorts::snapshot(Some(&container_name(&record.id)))
            .await
            .ensure_free(&wanted)
            .await
    }

    /// Auto-allocate the lowest free game port at or above 8211, together
    /// with the query port derived from it. Ports are first chosen clear of
    /// every instance's pair (even stopped ones, so a later start of that
    /// instance keeps working) and of everything the host already holds;
    /// when the host is that full, stopped instances' ports become eligible.
    async fn next_port(&self) -> u16 {
        let claims: Vec<PortClaims> = self
            .instances
            .read()
            .await
            .values()
            .map(|i| PortClaims::of(&i.record(), is_live(i)))
            .collect();
        let host = HostPorts::snapshot(None).await;
        let probe_binds = !host.sockets_known && !crate::docker::running_in_container();
        for strict in [true, false] {
            for port in 8211u16..=65500 {
                let query = super::ports::query_port_for(port);
                let pair = [(port, PortProto::Udp), (query, PortProto::Udp)];
                let free = claims.iter().all(|c| {
                    let same = first_conflict(&pair, &c.ports).is_some();
                    // The relaxed pass only respects instances that are up.
                    !same || (!strict && !c.live)
                }) && !host.is_held(port, PortProto::Udp)
                    && !host.is_held(query, PortProto::Udp);
                if free && (!probe_binds || port_bindable(port).await) {
                    return port;
                }
            }
        }
        8211
    }

    /// Create an instance. `quota_check` runs while the write lock is held so
    /// concurrent creates cannot both pass the same quota.
    pub async fn create(
        &self,
        mut record: InstanceRecord,
        quota_check: impl FnOnce(&[InstanceRecord], &mut InstanceRecord) -> anyhow::Result<()>,
    ) -> anyhow::Result<Arc<super::instance::Instance>> {
        record.resources.validate()?;
        if let Some(docker) = &record.docker {
            docker.validate()?;
        }
        record.palworld.validate()?;
        record.validate_ports()?;
        if self.capabilities.docker.is_none() {
            tracing::warn!("creating an instance without a reachable Docker daemon");
        }
        if record.port == 0 {
            record.port = self.next_port().await;
        }
        // Only an unset query port is derived. A port the caller actually
        // asked for is kept verbatim: if it conflicts, the create fails with
        // an explicit error instead of silently rewriting the request.
        if record.palworld.query_port == 0 {
            record.palworld.query_port = super::ports::query_port_for(record.port);
        }
        let mut instances = self.instances.write().await;
        // Quota, id, and port checks all run under the write lock (snapshots,
        // never re-locking) so concurrent creates cannot race past them.
        if instances.contains_key(&record.id) {
            bail!("instance id '{}' already exists", record.id);
        }
        let snapshot = claim_snapshot(&instances);
        // The check may also settle the new record's resource share (the
        // creator's quota slice), so it sees the record mutably.
        quota_check(
            snapshot
                .iter()
                .map(|(r, _)| r.clone())
                .collect::<Vec<_>>()
                .as_slice(),
            &mut record,
        )?;
        record.resources.validate()?;
        let probe = record.publishes();
        self.ensure_port_free(&record, &probe, &snapshot).await?;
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
        next.validate_ports()?;
        let instance = self
            .get(id)
            .await
            .ok_or_else(|| anyhow::anyhow!("instance '{id}' not found"))?;
        let current = instance.record();
        if next.id != current.id || next.owner != current.owner {
            bail!("instance id and owner cannot change");
        }
        let live = instance.server.snapshot().status.is_live();
        // The Steam login is only read by the panel's update job, never by
        // the game container: it may change while the server runs (fixing
        // a refused update while the old build keeps serving players).
        let launch_relevant = |p: &super::PalworldInstanceConfig| super::PalworldInstanceConfig {
            steam_username: None,
            steam_password: None,
            ..p.clone()
        };
        let relaunch_changed = next.docker != current.docker
            || next.resources != current.resources
            || next.port != current.port
            || launch_relevant(&next.palworld) != launch_relevant(&current.palworld);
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
            if next.publishes() != current.publishes() {
                // The edited instance is stopped (enforced above), so its old
                // ports are not live; compare against the others as they are.
                let claims: Vec<(InstanceRecord, PortClaims)> = instances
                    .values()
                    .filter(|i| i.record().id != next.id)
                    .map(|i| {
                        let record = i.record();
                        let claims = PortClaims::of(&record, is_live(i));
                        (record, claims)
                    })
                    .collect();
                // Probe only what is new: a port this instance already
                // published and keeps is checked again at start, so an
                // unrelated edit is not blocked by it.
                let before = current.publishes();
                let probe: Vec<HostPublish> = next
                    .publishes()
                    .into_iter()
                    .filter(|p| {
                        !before
                            .iter()
                            .any(|b| b.host == p.host && b.proto == p.proto && b.ip == p.ip)
                    })
                    .collect();
                self.ensure_port_free(&next, &probe, &claims).await?;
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
    /// files, backups, logs, and the game-files volume. Every instance is
    /// deletable — including the last one, which leaves the registry empty.
    pub async fn remove(&self, id: &str, delete_data: bool) -> anyhow::Result<()> {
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
    fn port_claims_overlap_only_when_a_port_is_equal() {
        let udp = |a: u16, b: u16| [(a, PortProto::Udp), (b, PortProto::Udp)];
        assert!(first_conflict(&udp(8211, 27015), &udp(8211, 27015)).is_some());
        // A query port landing on another game port collides.
        assert!(first_conflict(&udp(8211, 8300), &udp(8300, 27016)).is_some());
        assert_eq!(
            first_conflict(&udp(8211, 27015), &udp(8300, 27015)),
            Some((27015, PortProto::Udp))
        );
        // Adjacent ports are free: the reported bug ("ports within 2 of an
        // occupied port reject") blocked usable ports.
        assert!(first_conflict(&udp(8211, 27015), &udp(8212, 8213)).is_none());
        assert!(first_conflict(&udp(8211, 27015), &udp(8300, 27020)).is_none());
    }

    #[test]
    fn extra_ports_collide_only_on_the_same_protocol() {
        let ours = [(8211, PortProto::Udp), (17993, PortProto::Tcp)];
        // Another instance's REST publish on 17993/tcp collides.
        assert_eq!(
            first_conflict(&ours, &[(8300, PortProto::Udp), (17993, PortProto::Tcp)]),
            Some((17993, PortProto::Tcp))
        );
        // 17993/udp and 8211/tcp are different ports.
        assert!(
            first_conflict(&ours, &[(17993, PortProto::Udp), (8211, PortProto::Tcp)]).is_none()
        );
    }

    #[test]
    fn stopped_instances_do_not_hold_their_ports() {
        let stopped = PortClaims {
            ports: vec![(8211, PortProto::Udp), (27015, PortProto::Udp)],
            live: false,
        };
        let live = PortClaims {
            ports: vec![
                (8212, PortProto::Udp),
                (27016, PortProto::Udp),
                (17993, PortProto::Tcp),
            ],
            live: true,
        };
        let ours = |a: u16, b: u16| [(a, PortProto::Udp), (b, PortProto::Udp)];
        assert!(stopped.conflict(&ours(8211, 27015)).is_none());
        assert!(live.conflict(&ours(8212, 27015)).is_some());
        assert!(live.conflict(&ours(8213, 27015)).is_none());
        assert!(live.conflict(&[(17993, PortProto::Tcp)]).is_some());
    }
}
