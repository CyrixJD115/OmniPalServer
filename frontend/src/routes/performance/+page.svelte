<script lang="ts">
  /**
   * Live resource usage for the active instance. The layout owns the metrics
   * WebSocket (one per instance) and feeds `$metrics`; this page seeds an
   * hour of server-side history on open / instance switch and appends live
   * samples, so charts survive navigation and never mix instances.
   */
  import { untrack } from 'svelte';
  import { api } from '$lib/api/client';
  import { metrics } from '$stores/index';
  import { activeInstance, activeInstanceId, hostInfo } from '$stores/instances';
  import MetricChart from '$lib/components/performance/MetricChart.svelte';
  import { Cpu, HardDrive, Activity, ShieldCheck, Server, Gauge } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import StatTile from '$components/ui/StatTile.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  type Point = { t: number; cpu: number; mem: number; fps: number | null };
  const RANGES = [5, 15, 60] as const;
  let range = $state<(typeof RANGES)[number]>(15);
  let samples = $state<Point[]>([]);
  let loadingHistory = $state(true);

  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    samples = [];
    loadingHistory = true;
    api.getMetrics(true, 60)
      .then((r) => {
        if (mine !== epoch) return;
        const seeded = (r.history ?? []).map(([t, cpu, mem, fps]) => ({ t, cpu, mem, fps }));
        // Keep live samples that arrived while the request was in flight.
        const last = seeded.length ? seeded[seeded.length - 1].t : 0;
        samples = [...seeded, ...samples.filter((s) => s.t > last)];
      })
      .catch(() => undefined)
      .finally(() => { if (mine === epoch) loadingHistory = false; });
  });

  // Append live samples from the layout's metrics stream.
  $effect(() => {
    const m = $metrics;
    if (!m || m.status !== 'running' || typeof m.timestamp !== 'number') return;
    untrack(() => {
      const last = samples[samples.length - 1];
      if (last && m.timestamp <= last.t) return;
      const next = [...samples, { t: m.timestamp, cpu: m.cpu_percent, mem: m.memory_mb, fps: m.fps ?? null }];
      const cutoff = m.timestamp - 3600;
      samples = next[0].t < cutoff ? next.filter((s) => s.t >= cutoff) : next;
    });
  });

  const now = $derived(samples.length ? samples[samples.length - 1].t : Date.now() / 1000);
  const view = $derived(samples.filter((s) => s.t >= now - range * 60));
  const cpuPts = $derived(view.map((s) => ({ t: s.t, v: s.cpu })));
  const memPts = $derived(view.map((s) => ({ t: s.t, v: s.mem })));
  const fpsPts = $derived(view.map((s) => ({ t: s.t, v: s.fps })));
  const hasFps = $derived(view.some((s) => s.fps !== null));
  const running = $derived($metrics?.status === 'running');
  const memLimit = $derived($activeInstance?.resources.memory_mb ?? null);
  const cpuLimit = $derived($activeInstance?.resources.cpus ?? null);
  const cpuCap = $derived(cpuLimit ? cpuLimit * 100 : ($hostInfo?.cpu_count ?? 1) * 100);
  const hostMemPct = $derived($hostInfo ? (100 * $hostInfo.memory_used_mb) / Math.max(1, $hostInfo.memory_total_mb) : 0);
</script>

<div class="page">
  <PageHeader title="Performance" subtitle={$activeInstance?.name}>
    {#snippet actions()}
      <div class="segmented font-mono" role="group" aria-label="Time range">
        {#each RANGES as r (r)}
          <button type="button" onclick={() => (range = r)} aria-pressed={range === r}>{r === 60 ? '1h' : `${r}m`}</button>
        {/each}
      </div>
    {/snippet}
  </PageHeader>

  <div class="grid grid-cols-2 gap-3 lg:grid-cols-4">
    <StatTile label="Status" icon={Server} tone="text-primary-400">
      <p class="text-lg font-bold tracking-wider uppercase {running ? 'text-success-300' : 'text-surface-300'}">{$metrics?.status ?? '…'}</p>
      <p class="hint font-mono">{$metrics?.usage_source ?? ''}</p>
    </StatTile>
    <StatTile label="CPU" icon={Cpu} tone="text-success-400" value={running ? `${($metrics?.cpu_percent ?? 0).toFixed(1)}%` : '—'}
              hint={`of ${cpuCap}% (${cpuLimit ? `${cpuLimit} core limit` : `${$hostInfo?.cpu_count ?? '?'} cores`})`} />
    <StatTile label="Memory" icon={HardDrive} value={running ? `${Math.round($metrics?.memory_mb ?? 0).toLocaleString()} MB` : '—'}
              hint={`${memLimit ? `limit ${memLimit} MB` : 'of host memory'} · ${($metrics?.memory_percent ?? 0).toFixed(1)}%`}>
      <div class="bg-surface-800 h-1.5 overflow-hidden rounded-full">
        <div class="bg-primary-500 h-full transition-all duration-500" style="width: {Math.min(100, $metrics?.memory_percent ?? 0)}%"></div>
      </div>
    </StatTile>
    <StatTile label="FPS" icon={Gauge} tone="text-success-400" value={$metrics?.fps != null ? $metrics.fps.toFixed(1) : '—'}
              hint={$metrics?.fps != null ? 'reported by the game REST API' : running ? 'waiting for the game REST API' : 'server stopped'} />
  </div>

  <!-- charts -->
  {#if loadingHistory && samples.length === 0}
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">{#each [0, 1] as j (j)}<div class="card h-52 animate-pulse"></div>{/each}</div>
  {:else if samples.length === 0 && !running}
    <EmptyState icon={Activity} title="The server is stopped">
      <p>Usage history is recorded while it runs (the panel keeps the last hour).</p>
    </EmptyState>
  {:else}
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <MetricChart points={cpuPts} label="CPU usage" unit="%" color="teal" />
      <MetricChart points={memPts} label="Memory" unit=" MB" digits={0} color="pal" max={memLimit} />
      {#if hasFps}
        <MetricChart points={fpsPts} label="Server FPS" color="yellow" />
      {/if}
    </div>
  {/if}

  <!-- limits & host -->
  <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
    {#if $activeInstance}
      <div class="card text-xs space-y-2">
        <h2 class="card-header">Limits</h2>
        <p class="flex items-center gap-1.5 text-success-400">
          <ShieldCheck size={14} /> Enforced by the container runtime
        </p>
        <p class="text-muted">Memory limit <span class="font-mono text-surface-50">{memLimit ? `${memLimit} MB` : 'unlimited'}</span> · CPU limit <span class="font-mono text-surface-50">{cpuLimit ? `${cpuLimit} cores` : 'unlimited'}</span></p>
      </div>
    {/if}
    {#if $hostInfo}
      <div class="card text-xs space-y-2">
        <h2 class="card-header">Host</h2>
        <div class="flex items-center gap-2">
          <span class="text-muted w-16">Memory</span>
          <div class="flex-1 h-1.5 bg-surface-800/60 overflow-hidden"><div class="h-full {hostMemPct > 90 ? 'bg-error-400' : 'bg-success-500'}" style="width: {hostMemPct}%"></div></div>
          <span class="font-mono text-surface-50">{($hostInfo.memory_used_mb / 1024).toFixed(1)} / {($hostInfo.memory_total_mb / 1024).toFixed(1)} GB</span>
        </div>
        <p class="text-muted">{$hostInfo.cpu_count} cores · load (1m) <span class="font-mono text-surface-50">{$hostInfo.load_1.toFixed(2)}</span>
          · allocated <span class="font-mono text-surface-50">{$hostInfo.allocated.memory_mb} MB / {$hostInfo.allocated.cpus.toFixed(1)} CPU</span> across {$hostInfo.allocated.instances} instances</p>
      </div>
    {/if}
  </div>
</div>
