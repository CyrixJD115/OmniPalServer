<script lang="ts">
  /**
   * Everyone PalDefender knows about — online and saved — with guild and
   * position. This is the list the game's own REST API does not give: it
   * only shows who is online, never where they are.
   */
  import { PD_SEND_TYPES, pd, type PdPlayer } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { uniqueKeys } from '$lib/keys';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { Copy, Pause, Play, RefreshCw, Users } from '@lucide/svelte';

  let players = $state<PdPlayer[]>([]);
  let meta = $state<{ PlayerCount?: number; OnlineCount?: number } | null>(null);
  let error = $state('');
  let loading = $state(true);
  let search = $state('');
  let onlineOnly = $state(false);
  let auto = $state(true);
  let open = $state<string | null>(null);
  let form = $state({ reason: '', message: '', sendType: 'PlayerChat', banIp: false });
  let busy = $state(false);

  const canKick = $derived($activePermissions.includes('PLAYERS_KICK'));
  const canBan = $derived($activePermissions.includes('PLAYERS_BAN'));
  const canSend = $derived($activePermissions.includes('CONSOLE_SEND'));

  // "Online" is a judgement: PalDefender reports an IP only for a player
  // with a live connection, and its Status values are not documented.
  const isOnline = (p: PdPlayer) => !!p.IP;
  const keyOf = (p: PdPlayer) => p.UserId || p.PlayerUID || p.Name || '';
  const pos = (at?: { x?: number; y?: number; z?: number }) =>
    at && typeof at.x === 'number' ? `${at.x.toFixed(0)}, ${at.y?.toFixed(0) ?? '?'}, ${at.z?.toFixed(0) ?? '?'}` : '—';

  async function load() {
    if (document.hidden) return;
    try {
      const r = await pd.call<{ Meta?: { PlayerCount?: number; OnlineCount?: number }; Players?: PdPlayer[] }>('GET', 'players');
      players = r.Players ?? [];
      meta = r.Meta ?? null;
      error = '';
    } catch (e: any) {
      error = e.message;
    }
    loading = false;
  }

  $effect(() => {
    $isServerRunning;
    void load();
    const timer = auto ? setInterval(() => void load(), 5000) : undefined;
    return () => { if (timer) clearInterval(timer); };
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
    form = { reason: '', message: '', sendType: 'PlayerChat', banIp: false };
  }

  async function submit(p: PdPlayer) {
    const id = keyOf(p);
    busy = true;
    try {
      if (open?.endsWith(':kick')) await pd.call('POST', `kick/${encodeURIComponent(id)}`, { Reason: form.reason });
      else if (open?.endsWith(':ban')) await pd.call('POST', `ban/${encodeURIComponent(id)}`, { Reason: form.reason, IP: form.banIp });
      else {
        await pd.call('POST', 'SendPlayerMessage', { SendType: form.sendType, Message: form.message, UserID: id });
      }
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
  <div class="flex flex-wrap items-center gap-2 mb-3">
    <h2 class="card-header !mb-0 flex items-center gap-2"><Users size={14} class="text-teal-400" /> Players</h2>
    {#if meta}
      <span class="text-[10px] uppercase tracking-wider text-deep-400 font-mono">{meta.PlayerCount ?? players.length} known · {meta.OnlineCount ?? onlineCount} online</span>
    {/if}
    <span class="flex-1"></span>
    <input type="search" bind:value={search} placeholder="Search name or id" class="input w-48 text-xs py-1.5" aria-label="Search players" />
    <label class="flex items-center gap-1.5 text-[11px] text-deep-300 cursor-pointer" title="Shown as online when PalDefender reports an IP for the player">
      <input type="checkbox" bind:checked={onlineOnly} class="accent-pal-500" /> Online only</label>
    <button onclick={() => { auto = !auto; if (!auto) void load(); }} class="btn-ghost p-1.5" title={auto ? 'Pause auto-refresh' : 'Auto-refresh every 5 s'}
            aria-label={auto ? 'Pause auto-refresh' : 'Resume auto-refresh'}>{#if auto}<Pause size={13} />{:else}<Play size={13} />{/if}</button>
    <button onclick={load} class="btn-ghost p-1.5" title="Refresh now"><RefreshCw size={13} /></button>
  </div>

  {#if error}
    <div class="text-xs text-red-300 p-3 border border-red-600/40 bg-red-950/20">{error}</div>
  {:else if loading}
    <div class="h-24 bg-deep-800/40 animate-pulse"></div>
  {:else if shown.length === 0}
    <p class="text-deep-400 text-center py-6 text-xs">{players.length ? 'No player matches.' : 'PalDefender lists no players yet.'}</p>
  {:else}
    <div class="overflow-x-auto">
      <table class="w-full text-[11px]">
        <thead>
          <tr class="border-b border-deep-600/20 text-deep-400 uppercase tracking-wider text-[10px] text-left">
            <th class="px-2 py-1.5">Player</th><th class="px-2 py-1.5">Guild</th>
            <th class="px-2 py-1.5 text-right">World x, y, z</th><th class="px-2 py-1.5 text-right">Map x, y, z</th>
            <th class="px-2 py-1.5">IP</th><th class="px-2 py-1.5 text-right">Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as { player: p, key } (key)}
            {@const live = isOnline(p)}
            <tr class="border-b border-deep-700/20 align-top">
              <td class="px-2 py-1.5">
                <span class="status-dot {live ? 'running' : 'stopped'} inline-block mr-1.5 align-middle" title={live ? 'online' : 'offline / saved'}></span>
                <span class="text-strong font-medium">{p.Name || '—'}</span>
                <button onclick={() => copy(p.UserId || p.PlayerUID || '')} class="block font-mono text-deep-400 hover:text-pal-300 text-left" title="Copy id">
                  {p.UserId || p.PlayerUID || 'no id'}
                </button>
              </td>
              <td class="px-2 py-1.5 text-deep-300">{p.GuildName || '—'}</td>
              <td class="px-2 py-1.5 text-right font-mono text-deep-200">{pos(p.WorldLocation)}</td>
              <td class="px-2 py-1.5 text-right font-mono text-deep-200">{pos(p.MapLocation)}</td>
              <td class="px-2 py-1.5 font-mono text-deep-400">{p.IP || '—'}</td>
              <td class="px-2 py-1.5 text-right whitespace-nowrap">
                {#if canKick && live}<button class="btn-ghost text-[10px] px-1.5 py-0.5 text-yellow-300" onclick={() => toggle(`${key}:kick`)}>Kick</button>{/if}
                {#if canBan}<button class="btn-ghost text-[10px] px-1.5 py-0.5 text-red-300" onclick={() => toggle(`${key}:ban`)}>Ban</button>{/if}
                {#if canSend && live}<button class="btn-ghost text-[10px] px-1.5 py-0.5 text-pal-300" onclick={() => toggle(`${key}:message`)}>Message</button>{/if}
                {#if !canKick && !canBan && !canSend}<span class="text-deep-400">—</span>{/if}
              </td>
            </tr>
            {#if open === `${key}:kick` || open === `${key}:ban` || open === `${key}:message`}
              <tr class="border-b border-deep-700/20 bg-deep-900/40">
                <td colspan="6" class="px-2 py-2">
                  <div class="flex flex-wrap items-center gap-2 text-xs">
                    {#if open.endsWith(':message')}
                      <select bind:value={form.sendType} class="input text-xs py-1 w-44 font-mono" aria-label="Message type">
                        {#each PD_SEND_TYPES as t (t)}<option value={t}>{t}</option>{/each}
                      </select>
                      <input type="text" bind:value={form.message} placeholder="Message" maxlength="500" class="input text-xs py-1 flex-1 min-w-40" />
                    {:else}
                      <input type="text" bind:value={form.reason} placeholder="Reason (optional)" maxlength="200" class="input text-xs py-1 flex-1 min-w-40" />
                      {#if open.endsWith(':ban')}
                        <label class="flex items-center gap-1.5 text-deep-300 cursor-pointer" title="Also ban the player's IP address">
                          <input type="checkbox" bind:checked={form.banIp} class="accent-pal-500" /> Ban IP too</label>
                      {/if}
                    {/if}
                    <button onclick={() => submit(p)} disabled={busy || (open.endsWith(':message') && !form.message.trim())}
                            class="{open.endsWith(':kick') || open.endsWith(':ban') ? 'btn-danger' : 'btn-primary'} text-xs py-1 px-3 disabled:opacity-40">
                      {open.endsWith(':kick') ? 'Kick' : open.endsWith(':ban') ? 'Ban' : 'Send'}
                    </button>
                    <button onclick={() => (open = null)} class="btn-ghost text-xs py-1 px-2">Cancel</button>
                  </div>
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </div>
    <p class="mt-2 text-[10px] text-deep-400">
      PalDefender reports a position only after it has seen the player; “online” here means it currently lists an IP for them.
    </p>
  {/if}
</div>
