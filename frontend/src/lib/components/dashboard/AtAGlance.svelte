<script lang="ts">
  /**
   * Dashboard summary tiles: players online (game REST API), the last backup
   * and the next scheduled one, installed vs latest build, and UE4SS state.
   * Each tile links to its page and only loads what the user may see.
   */
  import { api } from '$lib/api/client';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { Users, HardDrive, ArrowUpCircle, CheckCircle2, XCircle, Puzzle } from '@lucide/svelte';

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
  let version = $state<{ installed: string | null; latest: string | null; update_available: boolean } | null>(null);

  const can = (p: string) => $activePermissions.includes(p);

  function ago(iso: string): string {
    const mins = Math.round((Date.now() - new Date(iso).getTime()) / 60_000);
    if (mins < 1) return 'just now';
    if (mins < 60) return `${mins} min ago`;
    if (mins < 1440) return `${Math.round(mins / 60)} h ago`;
    return `${Math.round(mins / 1440)} d ago`;
  }
  function until(iso: string): string {
    const mins = Math.round((new Date(iso).getTime() - Date.now()) / 60_000);
    return mins <= 0 ? 'due now' : mins < 60 ? `in ${mins} min` : `in ${Math.round(mins / 60)} h`;
  }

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
            latest: v.latest.manifest_id ?? v.latest.build_id ?? null,
            update_available: v.update_available,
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
</script>

<div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-4">
  {#if can('PLAYERS_VIEW')}
    <a href="/players" class="card !p-4 hover:border-pal-500/40 transition-colors block">
      <div class="flex items-center justify-between mb-2">
        <span class="text-[10px] uppercase tracking-wider text-deep-400">Players online</span>
        <Users size={15} class="text-teal-400" />
      </div>
      {#if !restOk}
        <p class="text-sm text-deep-400">REST API unavailable</p>
      {:else}
        <p class="text-2xl font-bold font-mono text-strong">{players?.count ?? 0}</p>
        <p class="text-[10px] text-deep-400 truncate" title={players?.names.join(', ')}>
          {players?.names.length ? players.names.join(', ') : 'nobody online'}
        </p>
      {/if}
    </a>
  {/if}

  {#if can('BACKUPS_VIEW')}
    <a href="/backups" class="card !p-4 hover:border-pal-500/40 transition-colors block">
      <div class="flex items-center justify-between mb-2">
        <span class="text-[10px] uppercase tracking-wider text-deep-400">Backups</span>
        <HardDrive size={15} class="text-pal-400" />
      </div>
      {#if backup?.at}
        <p class="text-sm font-semibold text-strong">{ago(backup.at)}</p>
        <p class="text-[10px] text-deep-400 flex items-center gap-1 mt-0.5">
          <span class="uppercase tracking-wider">{backup.label}</span>
          {#if backup.verified === true}<CheckCircle2 size={10} class="text-teal-400" /> verified
          {:else if backup.verified === false}<XCircle size={10} class="text-red-400" /> failed check
          {/if}
          {#if backup.enabled && backup.next}
            <span class="ml-auto">next {until(backup.next)}</span>
          {:else if backup.nativeCount}
            <span class="ml-auto">{backup.nativeCount} kept by the game</span>
          {/if}
        </p>
      {:else}
        <p class="text-sm text-deep-400">No backups yet</p>
      {/if}
    </a>
  {/if}

  {#if can('SERVER_VIEW')}
    <a href="/performance" class="card !p-4 hover:border-pal-500/40 transition-colors block">
      <div class="flex items-center justify-between mb-2">
        <span class="text-[10px] uppercase tracking-wider text-deep-400">Server build</span>
        <ArrowUpCircle size={15} class={version?.update_available ? 'text-yellow-300' : 'text-teal-400'} />
      </div>
      <p class="text-sm font-mono text-strong truncate">{version?.installed ?? 'not installed'}</p>
      <p class="text-[10px] text-deep-400 flex items-center gap-1 mt-0.5">
        {#if version?.update_available}
          <span class="text-yellow-300">update available</span>
        {:else}
          up to date
        {/if}
      </p>
    </a>
  {/if}

  {#if can('MODS_VIEW')}
    <a href="/mods" class="card !p-4 hover:border-pal-500/40 transition-colors block">
      <div class="flex items-center justify-between mb-2">
        <span class="text-[10px] uppercase tracking-wider text-deep-400">Mods</span>
        <Puzzle size={15} class="text-purple-400" />
      </div>
      <p class="text-sm text-strong truncate">UE4SS · logic · native</p>
      <p class="text-[10px] text-deep-400">Manage on the Mods page</p>
    </a>
  {/if}
</div>
