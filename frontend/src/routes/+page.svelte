<script lang="ts">
  /**
   * Dashboard: the server's vital signs for the active instance. The
   * overview is the status tiles and the summary that links to their pages;
   * performance is the live resource graphs (`/?tab=performance`). Status
   * and metrics come from the layout's streams; nothing is fetched here.
   */
  import { serverStatus, metrics, isServerUp } from '$stores/index';
  import { activeInstance } from '$stores/instances';
  import { formatUptime } from '$lib/utils';
  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';
  import { Clock, Cpu, Activity, Gauge, Puzzle, LayoutDashboard } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import StatTile from '$components/ui/StatTile.svelte';
  import ServerControls from '$components/ui/ServerControls.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import type { TabItem } from '$components/ui/types';
  import AtAGlance from '$lib/components/dashboard/AtAGlance.svelte';
  import PerformancePanel from '$lib/components/dashboard/PerformancePanel.svelte';

  type Tab = 'overview' | 'performance';
  const TABS: TabItem<Tab>[] = [
    { id: 'overview', label: 'Overview', icon: LayoutDashboard },
    { id: 'performance', label: 'Performance', icon: Activity },
  ];
  // `/?tab=performance`; the overview is the bare page.
  const tab = $derived(tabId(page.url, TABS));

  const statusTone = $derived($serverStatus.status === 'running' ? 'text-success-300' : $isServerUp ? 'text-warning-300' : 'text-error-300');
  const statusHint = $derived.by(() => {
    const a = $serverStatus.action;
    if (a?.state === 'running') return `${a.kind} in progress — until the new world is ready`;
    if (a?.state === 'failed' && a.message) return a.message;
    if (a?.state === 'done' && a.message) return a.message;
    return $serverStatus.pid ? `PID ${$serverStatus.pid} · build ${$serverStatus.build_id ?? '?'}` : '';
  });
  const pct = (n: number | undefined | null) => `${Math.min(100, Math.max(0, n ?? 0))}%`;
</script>

<div class="page">
  <PageHeader title="Dashboard" subtitle={$activeInstance?.name}>
    {#snippet actions()}
      <ServerControls />
    {/snippet}
  </PageHeader>

  {#if !$activeInstance}
    <EmptyState icon={Puzzle} title="No instances yet">
      <p>
        This panel manages one or more Palworld servers you create.
        <a href="/instances" class="text-primary-400 hover:underline">Create your first instance</a> to get started.
      </p>
    </EmptyState>
  {:else}
    <Tabs tabs={TABS} param="tab" label="Dashboard views" />

    {#if tab === 'performance'}
      <PerformancePanel />
    {:else}
      <div class="grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(13.5rem,1fr))]">
        <StatTile label="Status" icon={Gauge} tone={statusTone}>
          <p class="flex items-center gap-2 text-xl font-bold tracking-wider uppercase {statusTone}">
            <span class="status-dot {$serverStatus.status}"></span>
            {$serverStatus.status}
          </p>
          {#if statusHint}<p class="text-muted truncate text-xs" title={statusHint}>{statusHint}</p>{/if}
        </StatTile>

        <StatTile label="Uptime" icon={Clock} value={$serverStatus.uptime > 0 ? formatUptime($serverStatus.uptime) : '--:--:--'} />

        <StatTile label="CPU" icon={Cpu} tone="text-success-400" value={$metrics ? `${$metrics.cpu_percent.toFixed(1)}%` : '—'}>
          <div class="bg-surface-800 mt-1.5 h-1.5 overflow-hidden rounded-full">
            <div class="bg-success-500 h-full transition-all duration-500" style="width: {pct($metrics?.cpu_percent)}"></div>
          </div>
        </StatTile>

        <StatTile label="Memory" icon={Activity} value={$metrics?.memory_mb ? `${Math.round($metrics.memory_mb).toLocaleString()} MB` : '—'}>
          <div class="bg-surface-800 mt-1.5 h-1.5 overflow-hidden rounded-full">
            <div class="bg-primary-500 h-full transition-all duration-500" style="width: {pct($metrics?.memory_percent)}"></div>
          </div>
        </StatTile>
      </div>

      <AtAGlance instanceId={$activeInstance.id} />
    {/if}
  {/if}
</div>
