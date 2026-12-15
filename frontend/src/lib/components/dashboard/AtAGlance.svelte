<script lang="ts">
  /**
   * Dashboard summary tiles: players online (game REST API), the last backup
   * and the next scheduled one, the next scheduled restart, installed vs
   * latest build, and UE4SS state. Each tile links to its page and only
   * loads what the user may see.
   */
  import { api } from '$lib/api/client';
  import { activePermissions } from '$stores/instances';
  import { serverStatus, isServerRunning } from '$stores/index';
  import { ago, until } from '$lib/utils';
  import { Users, HardDrive, CalendarClock, CheckCircle2, XCircle, Package } from '@lucide/svelte';
  import StatTile from '$components/ui/StatTile.svelte';

  let { instanceId }: { instanceId: string } = $props();

  let players = $state<{ count: number; names: string[] } | null>(null);
  let restOk = $state(true);
  let backup = $state<{
    /** Newest of either source, and which one it is. */
    at: string | null;
    label: 'Palworld' | 'archive';
    verified: boolean | null;
    nativeCount: number;
    next: string | null;
    enabled: boolean;
  } | null>(null);
  let version = $state<{ installed: string | null; latest: string | null; update_available: boolean; failed: boolean } | null>(null);

  const can = (p: string) => $activePermissions.includes(p);

  let epoch = 0;
  async function reload() {
    const mine = ++epoch;
    if (can('PLAYERS_VIEW')) {
      api.listPlayers()
        .then((r) => {
          if (mine !== epoch) return;
          restOk = r.rest_ok;
          players = { count: r.count, names: r.players.map((p) => p.name) };
        })
        .catch(() => { if (mine === epoch) restOk = false; });
    }
    if (can('BACKUPS_VIEW')) {
      // Two sources: the game's own rolling backups and panel archives.
      Promise.all([
        api.listBackups(),
        api.listNativeBackups().catch(() => null),
        api.getSchedulerConfig().catch(() => null),
      ])
        .then(([list, native, sched]) => {
          if (mine !== epoch) return;
          const newest = list.backups[0];
          const newestNative = native?.backups[0] ?? null;
          const fromGame = !!newestNative && (!newest || newestNative.created > newest.modified);
          backup = {
            at: fromGame ? newestNative.created : newest?.modified ?? null,
            label: fromGame ? 'Palworld' : 'archive',
            verified: fromGame ? null : newest?.meta?.verified ?? null,
            nativeCount: native?.total ?? 0,
            next: sched?.enabled ? sched.status?.next_run ?? null : null,
            enabled: !!sched?.enabled,
          };
        })
        .catch(() => undefined);
    }
    if (can('SERVER_VIEW')) {
      api.serverVersion()
        .then((v) => {
          if (mine !== epoch) return;
          version = {
            installed: v.installed.build_id,
            latest: v.latest.ok ? v.latest.build_id ?? null : null,
            update_available: v.update_available,
            failed: v.last_update ? !v.last_update.ok : false,
          };
        })
        .catch(() => undefined);
    }
  }

  // Reload only on real changes: the instance switcher, a genuine
  // start/stop flip (a derived boolean — the status store itself emits an
  // object per WS frame and must not be a dependency), plus a slow tick so
  // "last backup"/"next run" stay current. The debounce collapses the
  // bursts a store emission storm would otherwise turn into fetch storms.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    instanceId;
    $isServerRunning;
    clearTimeout(timer);
    timer = setTimeout(() => void reload(), 150);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    const tick = setInterval(() => void reload(), 30_000);
    return () => clearInterval(tick);
  });

  // The schedule's live state arrives with the status stream (or the
  // status fetch at boot), so this tile needs no request of its own.
  const restart = $derived($serverStatus.restart ?? null);
</script>

<div class="grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(13.5rem,1fr))]">
  {#if can('PLAYERS_VIEW')}
    <StatTile label="Players online" icon={Users} href="/players" tone="text-success-400">
      {#if !restOk}
        <p class="text-surface-300 text-sm">REST API unavailable</p>
      {:else}
        <p class="text-surface-50 text-xl font-bold font-mono">{players?.count ?? 0}</p>
        <p class="text-muted truncate text-xs" title={players?.names.join(', ')}>
          {players?.names.length ? players.names.join(', ') : 'nobody online'}
        </p>
      {/if}
    </StatTile>
  {/if}

  {#if can('BACKUPS_VIEW')}
    <StatTile label="Backups" icon={HardDrive} href="/maintenance">
      {#if backup?.at}
        <p class="text-surface-50 text-lg font-bold">{ago(backup.at)}</p>
        <p class="text-muted flex items-center gap-1.5 text-xs">
          <span class="tracking-wider uppercase">{backup.label}</span>
          {#if backup.verified === true}<CheckCircle2 size={11} class="text-success-400" /> verified
          {:else if backup.verified === false}<XCircle size={11} class="text-error-400" /> failed check
          {/if}
          {#if backup.enabled && backup.next}
            <span class="ml-auto">next {until(backup.next)}</span>
          {:else if backup.nativeCount}
            <span class="ml-auto">{backup.nativeCount} kept by the game</span>
          {/if}
        </p>
      {:else}
        <p class="text-surface-300 text-sm">No backups yet</p>
      {/if}
    </StatTile>
  {/if}

  {#if can('SERVER_VIEW')}
    <StatTile label="Next restart" icon={CalendarClock} href="/maintenance?tab=restarts" tone={restart?.next_run ? 'text-primary-400' : 'text-muted'}>
      <p class="text-surface-50 text-lg font-bold">{restart?.next_run ? until(restart.next_run) : 'Not scheduled'}</p>
      <p class="text-muted truncate text-xs">
        {#if restart?.next_run}
          {#if restart.deferred}waiting for another operation{:else}{new Date(restart.next_run).toLocaleString()} · world is saved first{/if}
        {:else}
          Set a schedule on the Restart Schedule page
        {/if}
      </p>
    </StatTile>

    <StatTile label="Server build" icon={HardDrive} href="/maintenance?tab=updates" tone={version?.update_available || version?.failed ? 'text-warning-300' : 'text-success-400'}>
      <p class="text-surface-50 truncate font-mono text-lg font-bold">{version?.installed ?? 'not installed'}</p>
      <p class="text-muted flex items-center gap-1 text-xs">
        {#if $serverStatus.status === 'updating'}
          <span class="text-primary-300">updating…</span>
        {:else if version?.update_available}
          <span class="text-warning-300">build {version.latest ?? 'newer'} available</span>
        {:else if version?.failed}
          <span class="text-warning-300">last update failed</span>
        {:else if version?.latest}
          up to date
        {:else}
          latest build unknown
        {/if}
      </p>
    </StatTile>
  {/if}

  {#if can('MODS_VIEW')}
    <StatTile label="Mods" icon={Package} href="/mods" tone="text-secondary-400">
      <p class="text-surface-50 truncate text-lg font-bold">UE4SS · logic · native</p>
      <p class="text-muted text-xs">Manage on the Mods page</p>
    </StatTile>
  {/if}
</div>
