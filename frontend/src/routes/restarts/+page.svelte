<script lang="ts">
  /**
   * Restart Schedule: when the panel restarts the server on its own. The
   * editor owns the schedule; the tiles show its live state, which the
   * status stream keeps current.
   */
  import { api } from '$lib/api/client';
  import { serverStatus } from '$stores/index';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { relStamp } from '$lib/utils';
  import { CalendarClock, History, Flag, Server, Layers } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import StatTile from '$components/ui/StatTile.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import RestartScheduleCard from '$lib/components/restarts/RestartScheduleCard.svelte';

  const canEdit = $derived($activePermissions.includes('SERVER_MANAGE'));
  const live = $derived($serverStatus.restart ?? null);
  const result = $derived(live?.last_result ?? null);
  const resultTone = $derived(result?.startsWith('failed') ? 'text-error-300' : result?.startsWith('skipped') ? 'text-warning-300' : 'text-success-300');

  /** Re-read the status after a save so the tiles follow at once. */
  async function saved() {
    try { serverStatus.set(await api.getServerStatus()); } catch { /* the stream catches up */ }
  }
</script>

<div class="page">
  <PageHeader title="Restart Schedule" subtitle={$activeInstance ? `for ${$activeInstance.name}` : ''}>
    {#snippet meta()}
      {#if live?.next_run}
        <p class="text-muted mt-1 flex items-center gap-1.5 text-xs">
          <CalendarClock size={12} /> next at {relStamp(live.next_run)}
        </p>
      {/if}
    {/snippet}
  </PageHeader>

  {#if !$activeInstance}
    <EmptyState icon={Server} title="No instance selected">
      <p>Create an instance on the Instances page first.</p>
    </EmptyState>
  {:else}
    <div class="grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(15rem,1fr))]">
      <StatTile label="Next restart" icon={CalendarClock} tone={live?.next_run ? 'text-primary-400' : 'text-muted'}>
        <p class="text-surface-50 text-lg font-bold">{live?.next_run ? relStamp(live.next_run) : '—'}</p>
        <p class="text-muted text-xs">{live?.next_run ? 'Only fires while the server is running' : 'No restart scheduled'}</p>
      </StatTile>
      <StatTile label="Last run" icon={History}>
        <p class="text-surface-50 text-lg font-bold">{relStamp(live?.last_run)}</p>
        <p class="text-muted text-xs">{live?.deferred ? 'A slot is waiting for another operation to finish' : 'The panel saves the world first'}</p>
      </StatTile>
      <StatTile label="Last result" icon={Flag} tone={resultTone}>
        <p class="truncate text-lg font-bold {resultTone}">{result ?? '—'}</p>
        <p class="text-muted text-xs">{result ? (result.startsWith('failed') ? 'See the console for the reason' : 'Reported by the supervisor') : 'No run yet'}</p>
      </StatTile>
    </div>

    <div class="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,22rem)]">
      <RestartScheduleCard {canEdit} onsaved={saved} />

      <div class="space-y-4">
        <div class="card">
          <h2 class="card-header">How a restart runs</h2>
          <ol class="text-surface-200 list-decimal space-y-2 pl-5 text-sm leading-relaxed">
            <li>Players are warned in chat — first at the warning time you set, then 5 and 1 minute before.</li>
            <li>The panel asks the game to save the world over its REST API.</li>
            <li>The server stops gracefully and starts again; the instance reads <b>restarting</b> until the new world has loaded.</li>
          </ol>
          <p class="hint mt-3">
            A slot that arrives while the server is stopped or still booting is skipped, not queued.
          </p>
        </div>
        <div class="card">
          <h2 class="card-header">Related</h2>
          <div class="section-nav">
            <a href="/settings/server" class="section-nav-link justify-between">
              <span>Crash recovery &amp; timeouts</span><span class="section-nav-hint">Settings › Server</span>
            </a>
            <a href="/backups" class="section-nav-link justify-between">
              <span class="flex items-center gap-2"><Layers size={15} /> Backup schedule</span><span class="section-nav-hint">Backups</span>
            </a>
          </div>
        </div>
      </div>
    </div>
  {/if}
</div>
