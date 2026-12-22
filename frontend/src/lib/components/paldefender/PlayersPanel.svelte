<script lang="ts">
  /**
   * Everyone PalDefender knows about — online and saved — with guild and
   * position. This is the list the game's own REST API does not give: it
   * only shows who is online, never where they are. Kick and ban act on a
   * row; messages are sent from the Messages page.
   */
  import { pd, type PdPlayer } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { uniqueKeys } from '$lib/keys';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { Copy, Pause, Play, RefreshCw, Search, Users } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
  import PlayerCommand from './PlayerCommand.svelte';
  let players = $state<PdPlayer[]>([]);
  let meta = $state<{ PlayerCount?: number; OnlineCount?: number } | null>(null);
  let error = $state('');
  let loading = $state(true);
  let search = $state('');
  let onlineOnly = $state(false);
  let auto = $state(true);
  let open = $state<string | null>(null);
  let form = $state({ reason: '', banIp: false });
  let busy = $state(false);

  const canKick = $derived($activePermissions.includes('PLAYERS_KICK'));
  const canBan = $derived($activePermissions.includes('PLAYERS_BAN'));

  // "Online" is a judgement: PalDefender reports an IP only for a player
  // with a live connection, and its Status values are not documented.
  const isOnline = (p: PdPlayer) => !!p.IP;
  const keyOf = (p: PdPlayer) => p.UserId || p.PlayerUID || '';
  const pos = (at?: { x?: number; y?: number; z?: number }) =>
    at && typeof at.x === 'number' ? `${at.x.toFixed(0)}, ${at.y?.toFixed(0) ?? '?'}, ${at.z?.toFixed(0) ?? '?'}` : '—';

  let pending = false;
  const ready = $derived($isServerRunning && $overview?.rest.enabled);
  async function load() {
    if (!ready || pending || document.hidden) return;
    pending = true;
    try {
      const r = await pd.call<{ Meta?: { PlayerCount?: number; OnlineCount?: number }; Players?: PdPlayer[] }>('GET', 'players');
      players = r.Players ?? [];
      meta = r.Meta ?? null;
      error = '';
    } catch (e: any) {
      error = e.message;
    }
    pending = false;
    loading = false;
  }

  $effect(() => {
    if (!ready || !auto) return;
    void load();
    const timer = setInterval(load, 5000);
    document.addEventListener('visibilitychange', load);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', load);
    };
  });

  const shown = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return players
      .filter((p) => !onlineOnly || isOnline(p))
      .filter((p) => !q || [p.Name, p.UserId, p.PlayerUID, p.GuildName].some((v) => v?.toLowerCase().includes(q)))
      .sort((a, b) => Number(isOnline(b)) - Number(isOnline(a)) || (a.Name ?? '').localeCompare(b.Name ?? ''));
  });
  const onlineCount = $derived(players.filter(isOnline).length);

  // One row per player with a key that cannot repeat: the mod reports an
  // empty id when it has none, and names are anything.
  const rows = $derived.by(() => {
    const list = shown.map((player) => ({ player, key: '' }));
    const keys = uniqueKeys(list, ({ player }) => `${keyOf(player)}:${player.Name ?? ''}`);
    return list.map((row, i) => ({ ...row, key: keys[i] }));
  });

  function toggle(key: string) {
    open = open === key ? null : key;
    form = { reason: '', banIp: false };
  }

  async function submit(p: PdPlayer) {
    const id = keyOf(p);
    if (!id || !ready || busy) return;
    busy = true;
    try {
      if (open?.endsWith(':kick')) await pd.call('POST', `kick/${encodeURIComponent(id)}`, { Reason: form.reason });
      else await pd.call('POST', `ban/${encodeURIComponent(id)}`, { Reason: form.reason, IP: form.banIp });
      addToast(`Done: ${p.Name ?? id}`, 'success');
      open = null;
      await load();
    } catch (e: any) { addToast(e.message, 'error', 7000); }
    busy = false;
  }

  async function copy(text: string) {
    try { await navigator.clipboard.writeText(text); addToast('Copied', 'info', 1500); }
    catch { addToast('Clipboard unavailable', 'info'); }
  }
</script>


<div class="card">
  <div class="mb-3 flex flex-wrap items-center gap-2">
    <div class="relative min-w-48 flex-1">
      <Search size={13} class="text-muted pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2" />
      <input type="search" bind:value={search} placeholder="Search name or id" class="input pl-8" aria-label="Search players" />
    </div>
    <label class="text-surface-200 flex cursor-pointer items-center gap-2 text-sm" title="Shown as online when PalDefender reports an IP for the player">
      <input type="checkbox" bind:checked={onlineOnly} /> Online only
    </label>
    <div class="flex items-center gap-1">
      <button type="button" onclick={() => { auto = !auto; }} class="btn btn-ghost btn-icon"
              title={auto ? 'Pause auto-refresh' : 'Auto-refresh every 5 s'} aria-label={auto ? 'Pause auto-refresh' : 'Resume auto-refresh'}>
        {#if auto}<Pause size={13} />{:else}<Play size={13} />{/if}
      </button>
      <button type="button" onclick={load} disabled={!ready} class="btn btn-ghost btn-icon" title="Refresh now"><RefreshCw size={13} /></button>
    </div>
  </div>
  {#if ready && meta}
    <p class="hint mb-3">
      <b class="text-surface-100">{meta.OnlineCount ?? onlineCount} online</b> · {meta.PlayerCount ?? players.length} known to PalDefender.
      “Online” means the mod currently lists an IP for them; a position appears once it has seen them.
    </p>
  {/if}

  {#if !ready}
    <p class="hint">The player list will refresh when the server and REST API are available.</p>
  {:else if error}
    <Callout tone="danger">{error}</Callout>
  {:else if loading}
    <div class="bg-surface-900/40 h-24 animate-pulse rounded"></div>
  {:else if shown.length === 0}
    <EmptyState icon={Users} compact title={players.length ? 'No player matches.' : 'PalDefender lists no players yet.'} />
  {:else}
    <div class="overflow-x-auto">
      <table class="data-table">
        <thead>
          <tr>
            <th>Player</th><th>Guild</th>
            <th class="text-right">World x, y, z</th><th class="text-right">Map x, y, z</th>
            <th>IP</th><th class="text-right">Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as { player: p, key } (key)}
            {@const live = isOnline(p)}
            <tr>
              <td>
                <span class="status-dot {live ? 'running' : 'stopped'} mr-2 inline-block align-middle" title={live ? 'online' : 'offline / saved'}></span>
                <span class="text-surface-50 font-medium">{p.Name || '—'}</span>
                <button type="button" disabled={!keyOf(p)} onclick={() => copy(p.UserId || p.PlayerUID || '')} class="text-muted hover:text-primary-200 block text-left font-mono text-xs" title="Copy id">
                  {p.UserId || p.PlayerUID || 'no id'}
                </button>
              </td>
              <td class="text-surface-200">{p.GuildName || '—'}</td>
              <td class="text-right font-mono">{pos(p.WorldLocation)}</td>
              <td class="text-right font-mono">{pos(p.MapLocation)}</td>
              <td class="text-muted font-mono">{p.IP || '—'}</td>
              <td class="text-right whitespace-nowrap">
                <PlayerCommand player={keyOf(p)} />
                {#if canKick && live && keyOf(p)}<button type="button" class="btn btn-ghost btn-sm text-warning-300" onclick={() => toggle(`${key}:kick`)}>Kick</button>{/if}
                {#if canBan && keyOf(p)}<button type="button" class="btn btn-ghost btn-sm text-error-300" onclick={() => toggle(`${key}:ban`)}>Ban</button>{/if}
                {#if (!canKick && !canBan) || !keyOf(p)}<span class="text-muted">—</span>{/if}
              </td>
            </tr>
            {#if open === `${key}:kick` || open === `${key}:ban`}
              <tr>
                <td colspan="6" class="bg-surface-900/50">
                  <div class="flex flex-wrap items-center gap-2">
                    <input type="text" bind:value={form.reason} placeholder="Reason (optional)" maxlength="200" class="input w-auto min-w-56 flex-1" aria-label="Reason" />
                    {#if open.endsWith(':ban')}
                      <label class="text-surface-200 flex cursor-pointer items-center gap-2 text-sm" title="Also ban the player's IP address">
                        <input type="checkbox" bind:checked={form.banIp} /> Ban IP too
                      </label>
                    {/if}
                    <button type="button" onclick={() => submit(p)} disabled={busy} class="btn btn-sm {open.endsWith(':kick') ? 'btn-neutral' : 'btn-danger'}">
                      {open.endsWith(':kick') ? 'Kick' : 'Ban'}
                    </button>
                    <button type="button" onclick={() => (open = null)} class="btn btn-ghost btn-sm">Cancel</button>
                  </div>
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>
