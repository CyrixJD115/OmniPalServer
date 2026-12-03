//! One sampling loop for every instance plus the host. Container usage comes
//! from `docker stats`; game health (fps, players, uptime, version) from the
//! REST API of each running instance. Collection failures never take the
//! place of reported zeros: each instance carries its own `usage_source`.

use crate::instances::InstanceManager;
use crate::palworld::rest::{RestClient, ServerInfo, ServerMetrics};
use crate::server::{Status, now};
use omnipal_core::config::Config;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use sysinfo::{RefreshKind, System};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Samples kept per instance: one hour at the 2 s sampling interval.
const HISTORY_SAMPLES: usize = 1800;
/// REST polling cadence per running instance.
const REST_EVERY: Duration = Duration::from_secs(5);

/// One history point: (unix time, cpu %, memory MiB, server fps or None).
pub type Sample = (f64, f64, f64, Option<f64>);
type History = Arc<std::sync::Mutex<BTreeMap<String, std::collections::VecDeque<Sample>>>>;

#[derive(Clone, Debug, Default)]
struct GameStats {
    info: Option<ServerInfo>,
    metrics: Option<ServerMetrics>,
    checked: Option<Instant>,
}

#[derive(Clone)]
pub struct Metrics {
    /// Default instance in the single-server shape (performance page).
    pub latest: watch::Receiver<Value>,
    /// Host capacity plus per-instance usage: {"host": {...}, "instances": {...}}.
    pub all: watch::Receiver<Value>,
    /// Recent samples per instance (running periods only), oldest first.
    history: History,
}

/// Recursive directory size in bytes; IO errors count as zero for that entry.
fn dir_size(dir: &std::path::Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Host root-filesystem usage as (total_mb, used_mb).
fn host_disk_usage() -> Option<(f64, f64)> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let disk = disks
        .list()
        .iter()
        .filter(|d| d.mount_point() == std::path::Path::new("/"))
        .max_by_key(|d| d.total_space())
        .or_else(|| disks.list().iter().max_by_key(|d| d.total_space()))?;
    let total = disk.total_space() as f64 / 1048576.0;
    let used = total - disk.available_space() as f64 / 1048576.0;
    Some((total, used))
}

fn host_shape(system: &System) -> Value {
    let total = system.total_memory();
    let used = system.used_memory();
    json!({
        "memory_total_mb": total as f64 / 1048576.0,
        "memory_used_mb": used as f64 / 1048576.0,
        "memory_percent": if total > 0 { 100.0 * used as f64 / total as f64 } else { 0.0 },
        "cpu_count": system.cpus().len(),
        "load_1": System::load_average().one,
    })
}

fn stopped_metrics() -> Value {
    json!({"timestamp":now(),"status":"stopped","cpu_percent":0.0,"memory_mb":0.0,"memory_percent":0.0,"fps":null,"players":null})
}

impl Metrics {
    pub fn start(
        manager: Arc<InstanceManager>,
        _config: Arc<Config>,
        shutdown: CancellationToken,
    ) -> Self {
        let (latest_tx, latest) = watch::channel(stopped_metrics());
        let (all_tx, all) = watch::channel(json!({
            "timestamp": now(),
            "host": host_shape(&System::new()),
            "instances": {},
        }));
        let history: History = Arc::default();
        let recorder = history.clone();
        tokio::spawn(async move {
            let mut system = System::new_with_specifics(
                RefreshKind::nothing()
                    .with_memory(sysinfo::MemoryRefreshKind::everything())
                    .with_cpu(sysinfo::CpuRefreshKind::everything()),
            );
            let mut docker_usage: BTreeMap<String, (f64, f64)> = BTreeMap::new();
            let mut last_docker_stats = Instant::now() - Duration::from_secs(600);
            let mut game: BTreeMap<String, (RestClient, GameStats)> = BTreeMap::new();
            // Disk usage is a directory walk, so instances refresh one per
            // tick (staggered) at most once a minute each.
            let mut disk_cache: BTreeMap<String, f64> = BTreeMap::new();
            let mut disk_refreshed: BTreeMap<String, Instant> = BTreeMap::new();
            let mut host_disk: Option<(f64, f64)> = None;
            let mut last_host_disk = Instant::now() - Duration::from_secs(600);
            let mut ticker = tokio::time::interval(Duration::from_secs(2));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! { _=shutdown.cancelled()=>break, _=ticker.tick()=>{} }
                // Refresh docker usage at most every 6 seconds; `docker stats`
                // itself blocks for roughly two seconds per call.
                if last_docker_stats.elapsed() >= Duration::from_secs(6) {
                    docker_usage = crate::docker::stats_all().await;
                    last_docker_stats = Instant::now();
                }
                if last_host_disk.elapsed() >= Duration::from_secs(20) {
                    host_disk = host_disk_usage();
                    last_host_disk = Instant::now();
                }
                let instances = manager.list().await;
                // Game REST stats for running instances (staggered by cadence).
                for instance in &instances {
                    let id = instance.record().id;
                    let running = instance.server.snapshot().status == Status::Running;
                    let entry = game
                        .entry(id.clone())
                        .or_insert_with(|| (instance.rest.clone(), GameStats::default()));
                    if !running || entry.1.checked.is_some_and(|t| t.elapsed() < REST_EVERY) {
                        continue;
                    }
                    entry.1.checked = Some(Instant::now());
                    entry.1.info = entry.0.info().await.ok();
                    entry.1.metrics = entry.0.metrics().await.ok();
                }
                game.retain(|id, _| instances.iter().any(|i| i.record().id == *id));
                let samples: Vec<_> = instances
                    .iter()
                    .map(|i| {
                        let record = i.record();
                        (record, i.server.snapshot(), i.paths.root.clone())
                    })
                    .collect();
                // Pick the stalest instance disk sample (or a missing one).
                let stalest = instances
                    .iter()
                    .map(|i| {
                        let id = i.record().id;
                        let age = disk_refreshed
                            .get(&id)
                            .map_or(Duration::MAX, |t| t.elapsed());
                        (age, id, i.clone())
                    })
                    .max_by_key(|(age, _, _)| *age);
                if let Some((age, _, instance)) = stalest
                    && age >= Duration::from_secs(60)
                {
                    let id = instance.record().id;
                    let dir = instance.paths.root.clone();
                    if let Ok(bytes) = tokio::task::spawn_blocking(move || dir_size(&dir)).await {
                        disk_cache.insert(id.clone(), bytes as f64 / 1048576.0);
                    }
                    disk_refreshed.insert(id, Instant::now());
                }
                let docker_usage = docker_usage.clone();
                let disk_cache = disk_cache.clone();
                let host_disk = host_disk;
                let game = game.clone();
                let result = tokio::task::spawn_blocking(move || {
                    system.refresh_memory();
                    system.refresh_cpu_usage();
                    let mut host = host_shape(&system);
                    if let Some((total_mb, used_mb)) = host_disk {
                        host["disk_total_mb"] = json!(total_mb);
                        host["disk_used_mb"] = json!(used_mb);
                        host["disk_percent"] = json!(if total_mb > 0.0 {
                            100.0 * used_mb / total_mb
                        } else {
                            0.0
                        });
                    }
                    let mut map = serde_json::Map::new();
                    let host_memory = host["memory_total_mb"].as_f64().unwrap_or(0.0);
                    let stamp = now();
                    for (record, snapshot, _) in &samples {
                        let container = crate::instances::container_name(&record.id);
                        let (mut cpu, mut memory_mb) = docker_usage
                            .get(&container)
                            .cloned()
                            .unwrap_or((0.0, 0.0));
                        if snapshot.status != Status::Running {
                            cpu = 0.0;
                            memory_mb = 0.0;
                        }
                        let ceiling = record.resources.memory_mb.map(|m| m as f64).unwrap_or(host_memory);
                        let stats = game.get(&record.id);
                        let info = stats.and_then(|s| s.1.info.as_ref());
                        let metrics = stats.and_then(|s| s.1.metrics.as_ref());
                        map.insert(
                            record.id.clone(),
                            json!({
                                "id": record.id,
                                "name": record.name,
                                "timestamp": stamp,
                                "status": snapshot.status,
                                "cpu_percent": cpu,
                                "memory_mb": memory_mb,
                                "memory_percent": if ceiling > 0.0 { 100.0 * memory_mb / ceiling } else { 0.0 },
                                "disk_mb": disk_cache.get(&record.id).cloned().unwrap_or(0.0),
                                // Only what the game actually reports; null while
                                // stopped or before the REST API answers.
                                "fps": if snapshot.status == Status::Running { metrics.and_then(|m| m.server_fps) } else { None },
                                "players": if snapshot.status == Status::Running { metrics.and_then(|m| m.current_players) } else { None },
                                "max_players": metrics.and_then(|m| m.max_players),
                                "frame_time_ms": metrics.and_then(|m| m.frame_time_ms),
                                "server_uptime": metrics.and_then(|m| m.uptime),
                                "version": info.and_then(|i| i.version.clone()),
                                "server_name": info.and_then(|i| i.server_name.clone()),
                                "rest_ok": info.is_some(),
                                "usage_source": "docker-stats",
                                "limits": {
                                    "memory_mb": record.resources.memory_mb,
                                    "cpus": record.resources.cpus,
                                    "enforcement": "container",
                                },
                            }),
                        );
                    }
                    (system, json!({"timestamp": now(), "host": host, "instances": map}))
                })
                .await;
                match result {
                    Ok((s, data)) => {
                        system = s;
                        record_history(&recorder, &data);
                        if let Some(default) = data["instances"]
                            .get(crate::instances::DEFAULT_INSTANCE)
                            .cloned()
                        {
                            latest_tx.send_replace(default);
                        }
                        all_tx.send_replace(data);
                    }
                    Err(e) => {
                        // One failed sample must not end metrics collection for
                        // the rest of the process lifetime.
                        tracing::error!(%e, "metrics sample failed; continuing");
                        system = System::new_with_specifics(
                            RefreshKind::nothing()
                                .with_memory(sysinfo::MemoryRefreshKind::everything())
                                .with_cpu(sysinfo::CpuRefreshKind::everything()),
                        );
                    }
                }
            }
        });
        Self {
            latest,
            all,
            history,
        }
    }

    /// Samples for one instance newer than `since` (unix seconds).
    pub fn history(&self, id: &str, since: f64) -> Vec<Sample> {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(|q| q.iter().filter(|s| s.0 >= since).copied().collect())
            .unwrap_or_default()
    }
}

fn record_history(history: &History, data: &Value) {
    let Some(instances) = data["instances"].as_object() else {
        return;
    };
    let mut h = history.lock().unwrap_or_else(|e| e.into_inner());
    h.retain(|id, _| instances.contains_key(id));
    for (id, m) in instances {
        if m["status"] != json!(Status::Running) {
            continue;
        }
        let q = h.entry(id.clone()).or_default();
        q.push_back((
            m["timestamp"].as_f64().unwrap_or_default(),
            m["cpu_percent"].as_f64().unwrap_or_default(),
            m["memory_mb"].as_f64().unwrap_or_default(),
            m["fps"].as_f64(),
        ));
        while q.len() > HISTORY_SAMPLES {
            q.pop_front();
        }
    }
}
