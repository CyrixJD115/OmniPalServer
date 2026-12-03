<script lang="ts">
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { userPermissions } from '$stores/auth';
  import { activeInstance } from '$stores/instances';
  import type { PlayerRecord, WhitelistDoc, WhitelistEntry, BanEntry, Player } from '$types/index';
  import PlayerTable from '$lib/components/players/PlayerTable.svelte';
  import PlayerActionDialog from '$lib/components/players/PlayerActionDialog.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { Users, RotateCw, Search, ListChecks, Ban as BanIcon, History, Plus, X, Loader2, ShieldOff } from '@lucide/svelte';

  type Tab = 'online' | 'all' | 'whitelist' | 'bans';
  type PlayerAction = 'kick' | 'ban' | 'unban' | 'whitelist_add' | 'whitelist_remove' | 'forget';
  let tab = $state<Tab>('online');
  let onlinePlayers = $state<Player[]>([]);
  let restOk = $state(true);
  let restError = $state('');
  let history = $state<PlayerRecord[]>([]);
  let whitelist = $state<WhitelistDoc | null>(null);
  let bans = $state<BanEntry[]>([]);
  let running = $state(false);
  let loading = $state(true);
  let query = $state('');
  let newUserId = $state('');
  let newName = $state('');
  let dialog = $state<{ action: PlayerAction; player: PlayerRecord } | null>(null);
  let confirm = $state<{ action: PlayerAction; target: string; title: string; message: string } | null>(null);
  let busy = $state(false);

  const can = $derived({
    kick: $userPermissions.includes('PLAYERS_KICK'),
    ban: $userPermissions.includes('PLAYERS_BAN'),
  });

  let epoch = 0;
  async function load(quiet = false) {
    const mine = ++epoch;
    if (!quiet) loading = true;
    try {
      const online = await api.listPlayers().catch((e: any) => {
        restOk = false;
        restError = e.message ?? '';
        return { count: 0, players: [], rest_ok: false } as { count: number; players: Player[]; rest_ok: boolean };
      });
      if (mine !== epoch) return;
      onlinePlayers = online.players;
      restOk = online.rest_ok;
      const known = await api.knownPlayers();
      if (mine !== epoch) return;
      history = known.players;
      whitelist = known.whitelist;
      bans = known.bans;
      running = known.running;
    } catch (e: any) {
      if (mine === epoch && !quiet) addToast(`Failed to load players: ${e.message}`, 'error');
    } finally {
      if (mine === epoch) loading = false;
    }
  }

  // Reload on instance switch; poll quietly while the server runs.
  $effect(() => {
    $activeInstance?.id;
    history = [];
    void load();
    const t = setInterval(() => { if (running && !document.hidden) void load(true); }, 20_000);
    return () => clearInterval(t);
  });

  const onlineKeys = $derived(new Set(onlinePlayers.map((p) => p.userId)));
  const onlineNames = $derived(new Set(onlinePlayers.map((p) => p.name.toLowerCase())));
  const onlineHistory = $derived(
    history.filter((p) => p.online_since !== null || onlineNames.has(p.name.toLowerCase())),
  );
  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = tab === 'online' ? onlineHistory : tab === 'all' ? history : [];
    return q ? list.filter((p) => p.name.toLowerCase().includes(q) || (p.user_id ?? '').toLowerCase().includes(q)) : list;
  });
  const whitelistEntries = $derived(whitelist?.entries ?? []);

  async function run(action: PlayerAction, target: string, extra: { reason?: string; userid?: string } = {}) {
    busy = true;
    try {
      const r = await api.playerAction(action, target, extra);
      addToast(r.message, 'success');
      dialog = null;
      await load(true);
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    } finally {
      busy = false;
    }
  }

  function onaction(action: PlayerAction, p: PlayerRecord) {
    if (action === 'kick' || action === 'ban') {
      dialog = { action, player: p };
    } else if (action === 'forget') {
      confirm = { action, target: p.name, title: `Forget ${p.name}?`, message: 'Removes their join history (sessions, playtime, ids). The whitelist and ban ledger are not touched.' };
    } else {
      void run(action, p.name, { userid: p.user_id ?? undefined });
    }
  }

  async function toggleWhitelist(p: PlayerRecord) {
    const action = p.whitelisted ? 'whitelist_remove' : 'whitelist_add';
    if (action === 'whitelist_add') {
      busy = true;
      try {
        await api.addWhitelistEntry({ userid: p.user_id ?? undefined, name: p.name });
        addToast(`${p.name} whitelisted`, 'success');
        await load(true);
      } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
      busy = false;
    } else {
      confirm = { action, target: p.name, title: `Remove ${p.name} from the whitelist?`, message: 'They will be kicked at the next enforcement poll if they join again.' };
    }
  }

  async function addEntry(e: Event) {
    e.preventDefault();
    const userid = newUserId.trim();
    const name = newName.trim();
    if (!userid && !name) return;
    newUserId = '';
    newName = '';
    busy = true;
    try {
      await api.addWhitelistEntry({ userid: userid || undefined, name: name || undefined });
      addToast('Whitelist entry added', 'success');
      await load(true);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
    busy = false;
  }

  async function removeEntry(entry: WhitelistEntry) {
    busy = true;
    try {
      await api.removeWhitelistEntry({ userid: entry.userid ?? undefined, name: entry.name ?? undefined });
      addToast('Whitelist entry removed', 'success');
      await load(true);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
    busy = false;
  }

  async function unban(userid: string) {
    busy = true;
    try {
      await api.unban(userid);
      addToast(`${userid} unbanned`, 'success');
      await load(true);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
    busy = false;
  }

  const tabs = $derived([
    { id: 'online' as const, label: 'Online', icon: Users, count: onlinePlayers.length },
    { id: 'all' as const, label: 'All players', icon: History, count: history.length },
    { id: 'whitelist' as const, label: 'Whitelist', icon: ListChecks, count: whitelistEntries.length },
    { id: 'bans' as const, label: 'Bans', icon: BanIcon, count: bans.length },
  ]);
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">Players</h1>
      <div class="accent-divider mt-2 w-32"></div>
    </div>
    <button onclick={() => load()} class="btn-ghost p-2" title="Refresh"><RotateCw size={14} /></button>
  </div>

  {#if !restOk}
    <div class="card border-yellow-500/40 text-xs text-deep-300 flex items-start gap-2">
      <ShieldOff size={14} class="text-yellow-400 mt-0.5 shrink-0" />
      <span>
        {running
          ? 'The game REST API is not answering — is RESTAPIEnabled pinned and the AdminPassword set? The online list and moderation need it.'
          : 'The server is stopped; the online list needs it running.'}
        {#if restError}<span class="text-deep-400 block font-mono text-[10px] mt-1">{restError}</span>{/if}
      </span>
    </div>
  {/if}

  <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px" role="tablist">
    {#each tabs as t (t.id)}
      <button role="tab" aria-selected={tab === t.id} onclick={() => (tab = t.id)}
              class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t flex items-center gap-1.5
                     {tab === t.id ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
        <t.icon size={12} /> {t.label}
        {#if t.count !== undefined}<span class="text-deep-400">({t.count})</span>{/if}
      </button>
    {/each}
  </div>

  {#if tab === 'online' || tab === 'all'}
    <div class="card">
      <div class="flex flex-wrap items-center gap-2 mb-3">
        <div class="relative flex-1 min-w-48">
          <Search size={13} class="absolute left-2.5 top-1/2 -translate-y-1/2 text-deep-400" />
          <input bind:value={query} class="input w-full text-xs py-1.5 pl-8" placeholder="Search name or userId…" />
        </div>
      </div>
      {#if loading && history.length === 0}
        <p class="text-center py-8 text-xs text-deep-400"><Loader2 size={14} class="inline animate-spin" /> Loading…</p>
      {:else if filtered.length === 0}
        <p class="text-center py-8 text-xs text-deep-400">
          {tab === 'online' ? 'Nobody is online right now.' : 'No player history yet — records appear when players join.'}
        </p>
      {:else}
        <PlayerTable players={filtered} {onlineKeys} {can}
          onaction={onaction} ontogglewhitelist={toggleWhitelist} />
      {/if}
    </div>
  {:else if tab === 'whitelist'}
    <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
      <div class="card lg:col-span-2">
        <div class="flex items-center justify-between mb-3">
          <h2 class="card-header !mb-0">Whitelist ({whitelistEntries.length})</h2>
          <button onclick={() => whitelist && api.updateWhitelist({ enabled: !whitelist.enabled }).then(() => load(true))}
                  disabled={!can.ban || !whitelist}
                  class="text-xs px-3 py-1.5 border {whitelist?.enabled ? 'border-teal-500/40 text-teal-300' : 'border-deep-600/40 text-deep-300'} uppercase tracking-wider">
            {whitelist?.enabled ? 'Enforced — click to disable' : 'Disabled — click to enforce'}
          </button>
        </div>
        <p class="text-[11px] text-deep-400 leading-relaxed mb-3">
          Palworld has no native whitelist. When enabled, the panel polls the game's online list every few seconds and
          <b class="text-deep-200">kicks any player who is not on this list</b> (by userId or name — names can be spoofed,
          so add the userId once they have joined once). There is a short window between join and kick.
        </p>
        <div class="space-y-1">
          {#each whitelistEntries as entry (entry.userid ?? entry.name)}
            <div class="flex justify-between items-center gap-3 p-2 pal-slot text-xs">
              <span class="min-w-0">
                <span class="block font-mono text-deep-200 truncate">{entry.name ?? entry.userid}</span>
                {#if entry.name && entry.userid}<span class="text-[10px] text-deep-400 font-mono">{entry.userid}</span>{/if}
                <span class="text-[10px] text-deep-500 block">added by {entry.added_by || '—'}</span>
              </span>
              {#if can.ban}
                <button onclick={() => removeEntry(entry)} class="btn-ghost text-[10px] px-2 py-1 text-red-300 flex items-center gap-1 shrink-0"><X size={11} /> Remove</button>
              {/if}
            </div>
          {:else}
            <p class="text-deep-400 text-center py-6 text-xs">No entries. Whitelist a player from the Players tab, or add one below.</p>
          {/each}
        </div>
      </div>
      <div class="card space-y-3">
        <h2 class="card-header">Add entry</h2>
        <form onsubmit={addEntry} class="space-y-2 text-xs">
          <label class="block">
            <span class="block text-deep-400 uppercase tracking-wider mb-1">userId</span>
            <input bind:value={newUserId} class="input w-full font-mono" placeholder="steam_7656…" />
          </label>
          <label class="block">
            <span class="block text-deep-400 uppercase tracking-wider mb-1">or name</span>
            <input bind:value={newName} class="input w-full" placeholder="PlayerName" />
          </label>
          <button type="submit" disabled={!can.ban || busy || (!newUserId.trim() && !newName.trim())}
                  class="btn-primary w-full text-xs py-2 flex items-center justify-center gap-1.5 disabled:opacity-40">
            <Plus size={13} /> Add to whitelist
          </button>
        </form>
        {#if whitelist}
          <label class="block text-xs">
            <span class="block text-deep-400 uppercase tracking-wider mb-1">Kick message</span>
            <input value={whitelist.message}
                   onchange={(e) => api.updateWhitelist({ message: (e.currentTarget as HTMLInputElement).value }).then(() => load(true))}
                   class="input w-full" maxlength="200" />
          </label>
        {/if}
      </div>
    </div>
  {:else if tab === 'bans'}
    <div class="card">
      <h2 class="card-header">Ban ledger ({bans.length})</h2>
      <p class="text-[11px] text-deep-400 leading-relaxed mb-3">
        Palworld never lists its bans back, so the panel keeps this ledger for every ban it performs. Unbanning calls the
        game REST API and drops the ledger row.
      </p>
      <div class="space-y-1">
        {#each bans as b (b.userid)}
          <div class="flex justify-between items-center gap-3 p-2 pal-slot text-xs">
            <span class="min-w-0">
              <span class="block font-mono text-deep-200 truncate">{b.name ?? b.userid}</span>
              <span class="text-[10px] text-deep-400">
                {#if b.name}{b.userid} · {/if}
                {#if b.reason}{b.reason} · {/if}
                banned by {b.banned_by || '—'} {new Date(b.banned_at).toLocaleDateString()}
              </span>
            </span>
            {#if can.ban}
              <button onclick={() => unban(b.userid)} class="btn-ghost text-[10px] px-2 py-1 text-teal-300">Unban</button>
            {/if}
          </div>
        {:else}
          <p class="text-deep-400 text-center py-6 text-xs">No bans recorded.</p>
        {/each}
      </div>
    </div>
  {/if}
</div>

<PlayerActionDialog action={dialog?.action === 'kick' ? 'kick' : dialog?.action === 'ban' ? 'ban' : null}
  target={dialog?.player.name ?? ''} busy={busy}
  onsubmit={(extra) => { const d = dialog; dialog = null; if (d) void run(d.action, d.player.name, { reason: extra.reason, userid: d.player.user_id ?? undefined }); }}
  oncancel={() => (dialog = null)} />
<ConfirmDialog open={confirm !== null} title={confirm?.title ?? ''} message={confirm?.message ?? ''}
  confirmText="Confirm" variant={confirm?.action === 'whitelist_remove' ? 'warning' : 'danger'}
  onconfirm={() => { const c = confirm; confirm = null; if (c) void run(c.action, c.target); }}
  oncancel={() => (confirm = null)} />
