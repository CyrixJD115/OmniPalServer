<script lang="ts">
  import { api } from '$lib/api/client';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { activeInstance, activeInstanceId, activePermissions } from '$stores/instances';
  import type { PlayerRecord, WhitelistDoc, WhitelistEntry, BanEntry, Player } from '$types/index';
  import PlayerTable from '$lib/components/players/PlayerTable.svelte';
  import PlayerActionDialog from '$lib/components/players/PlayerActionDialog.svelte';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import Field from '$components/ui/Field.svelte';
  import Switch from '$components/ui/Switch.svelte';
  import type { TabItem } from '$components/ui/types';
  import { Users, RotateCw, Search, ListChecks, Ban as BanIcon, History, Plus, X, Loader2 } from '@lucide/svelte';

  type Tab = 'online' | 'all' | 'whitelist' | 'bans';
  type PlayerAction = 'kick' | 'ban' | 'unban' | 'whitelist_add' | 'whitelist_remove' | 'forget';
  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';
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
    kick: $activePermissions.includes('PLAYERS_KICK'),
    ban: $activePermissions.includes('PLAYERS_BAN'),
  });

  let epoch = 0;
  async function load(quiet = false) {
    const mine = ++epoch;
    if (!quiet) loading = true;
    try {
      const online = await api.listPlayers().catch((e: any) => {
        return { count: 0, players: [], rest_ok: false, error: e.message };
      });
      if (mine !== epoch) return;
      onlinePlayers = online.players;
      restOk = online.rest_ok;
      restError = online.error ?? '';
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
    $activeInstanceId;
    $isServerRunning;
    void load();
    const t = setInterval(() => { if (running && !document.hidden) void load(true); }, 20_000);
    return () => clearInterval(t);
  });

  const onlineKeys = $derived(new Set(onlinePlayers.filter(p => !p.loading).map(p => p.user_id || `name:${p.name.toLowerCase()}`)));
  const onlineHistory = $derived(
    history.filter((p) => p.online_since !== null || onlineKeys.has(p.user_id ?? `name:${p.name.toLowerCase()}`)),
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
      confirm = { action, target: p.key, title: `Forget ${p.name}?`, message: 'Removes their join history (sessions, playtime, ids). The whitelist and ban ledger are not touched.' };
    } else {
      void run(action, p.key, { userid: p.user_id ?? undefined });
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
      confirm = { action, target: p.key, title: `Remove ${p.name} from the whitelist?`, message: 'They will be kicked at the next enforcement poll if they join again.' };
    }
  }

  async function addEntry(e: Event) {
    e.preventDefault();
    const userid = newUserId.trim();
    const name = newName.trim();
    if (!userid && !name) return;
    if (busy || !can.ban) return;
    busy = true;
    try {
      await api.addWhitelistEntry({ userid: userid || undefined, name: name || undefined });
      newUserId = '';
      newName = '';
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

  const tabs = $derived<TabItem<Tab>[]>([
    { id: 'online', label: 'Online', icon: Users, count: onlineHistory.length },
    { id: 'all', label: 'All players', icon: History, count: history.length },
    { id: 'whitelist', label: 'Whitelist', icon: ListChecks, count: whitelistEntries.length },
    { id: 'bans', label: 'Bans', icon: BanIcon, count: bans.length },
  ]);
  // `/players?tab=bans`
  const tab = $derived(tabId(page.url, tabs));
</script>

<div class="page">
  <PageHeader title="Players" subtitle={$activeInstance ? `Who is on ${$activeInstance.name}, and who has been` : ''}>
    {#snippet actions()}
      <button type="button" onclick={() => load()} disabled={loading} class="btn btn-neutral btn-sm gap-2">
        <RotateCw size={13} /> Refresh
      </button>
    {/snippet}
  </PageHeader>

  {#if !restOk}
    <Callout tone="warning">
      <p>
        {running
          ? 'The game REST API is not answering — is RESTAPIEnabled pinned and the AdminPassword set? The online list and moderation need it.'
          : 'The server is stopped; the online list needs it running.'}
      </p>
      {#if restError}<p class="mt-1 font-mono text-xs opacity-80">{restError}</p>{/if}
    </Callout>
  {/if}

  <Tabs {tabs} param="tab" label="Player views" />

  {#if tab === 'online' || tab === 'all'}
    <div class="card">
      <div class="mb-3 flex flex-wrap items-center gap-2">
        <div class="relative min-w-48 flex-1">
          <Search size={13} class="text-muted pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2" />
          <input bind:value={query} class="input pl-8" placeholder="Search name or userId…" aria-label="Search players" />
        </div>
      </div>
      {#if loading && history.length === 0}
        <p class="text-muted flex items-center justify-center gap-2 py-8 text-sm"><Loader2 size={14} class="animate-spin" /> Loading…</p>
      {:else if filtered.length === 0}
        <p class="text-muted py-8 text-center text-sm">
          {query.trim() ? 'No players match this search.' : tab === 'online' ? 'Nobody is online right now.' : 'No player history yet — records appear when players join.'}
        </p>
      {:else}
        <PlayerTable players={filtered} {onlineKeys} {can}
          onaction={onaction} ontogglewhitelist={toggleWhitelist} />
      {/if}
    </div>
  {:else if tab === 'whitelist'}
    <div class="grid grid-cols-1 gap-4 lg:grid-cols-3">
      <div class="card lg:col-span-2">
        <div class="mb-1 flex flex-wrap items-center justify-between gap-3">
          <h2 class="card-header mb-0!">Whitelist ({whitelistEntries.length})</h2>
          <Switch checked={whitelist?.enabled ?? false} disabled={!can.ban || !whitelist} name="Enforce the whitelist"
                  onchange={() => whitelist && api.updateWhitelist({ enabled: !whitelist.enabled }).then(() => load(true)).catch((e: any) => addToast(e.message, 'error'))} />
        </div>
        <p class="hint mb-4">
          Palworld has no native whitelist. When enforced, the panel polls the game's online list every few seconds and
          <b class="text-surface-100">kicks any player who is not on this list</b>. When a userId is set, only that account matches.
          Name-only entries can be spoofed. Add the same name with a userId to bind it to that account.
          There is a short window between join and kick.
        </p>
        <div class="space-y-1.5">
          {#each whitelistEntries as entry (entry.userid ? 'id:' + entry.userid : 'name:' + entry.name)}
            <div class="well flex items-center justify-between gap-3 px-3 py-2 text-sm">
              <span class="min-w-0">
                <span class="text-surface-100 block truncate font-mono">{entry.name ?? entry.userid}</span>
                {#if entry.name && entry.userid}<span class="text-muted font-mono text-xs">{entry.userid}</span>{/if}
                <span class="text-muted block text-xs">added by {entry.added_by || '—'}</span>
              </span>
              {#if can.ban}
                <button type="button" onclick={() => removeEntry(entry)} class="btn btn-ghost btn-sm text-error-300 shrink-0 gap-1"><X size={11} /> Remove</button>
              {/if}
            </div>
          {:else}
            <p class="text-muted py-6 text-center text-sm">No entries. Whitelist a player from the Players tab, or add one here.</p>
          {/each}
        </div>
      </div>
      <div class="card space-y-4 self-start">
        <h2 class="card-header">Add an entry</h2>
        <form onsubmit={addEntry} class="space-y-4">
          <Field label="userId"><input bind:value={newUserId} disabled={!can.ban || busy} class="input font-mono" placeholder="steam_7656…" /></Field>
          <Field label="Player name"><input bind:value={newName} disabled={!can.ban || busy} class="input" placeholder="PlayerName" /></Field>
          <button type="submit" disabled={!can.ban || busy || (!newUserId.trim() && !newName.trim())} class="btn btn-primary w-full gap-1.5">
            <Plus size={13} /> Add to whitelist
          </button>
        </form>
        {#if whitelist}
          <Field label="Kick message" hint="Shown to a player who is kicked for not being on the list.">
            <input disabled={!can.ban || busy} value={whitelist.message} class="input" maxlength="200"
                   onchange={(e) => api.updateWhitelist({ message: (e.currentTarget as HTMLInputElement).value }).then(() => load(true)).catch((err: any) => addToast(err.message, 'error'))} />
          </Field>
        {/if}
      </div>
    </div>
  {:else if tab === 'bans'}
    <div class="card">
      <h2 class="card-header">Ban ledger ({bans.length})</h2>
      <p class="hint mb-4">
        Palworld never lists its bans back, so the panel keeps this ledger for every ban it performs. Unbanning calls the
        game REST API and drops the ledger row.
      </p>
      <div class="space-y-1.5">
        {#each bans as b (b.userid)}
          <div class="well flex items-center justify-between gap-3 px-3 py-2 text-sm">
            <span class="min-w-0">
              <span class="text-surface-100 block truncate font-mono">{b.name ?? b.userid}</span>
              <span class="text-muted text-xs">
                {#if b.name}{b.userid} · {/if}
                {#if b.reason}{b.reason} · {/if}
                banned by {b.banned_by || '—'} {new Date(b.banned_at).toLocaleDateString()}
              </span>
            </span>
            {#if can.ban}
              <button type="button" onclick={() => unban(b.userid)} class="btn btn-ghost btn-sm text-success-300 shrink-0">Unban</button>
            {/if}
          </div>
        {:else}
          <p class="text-muted py-6 text-center text-sm">No bans recorded.</p>
        {/each}
      </div>
    </div>
  {/if}
</div>

<PlayerActionDialog action={dialog?.action === 'kick' ? 'kick' : dialog?.action === 'ban' ? 'ban' : null}
  target={dialog ? `${dialog.player.name} (${dialog.player.user_id ?? 'no user ID'})` : ''} busy={busy}
  onsubmit={(extra) => { const d = dialog; dialog = null; if (d) void run(d.action, d.player.key, { reason: extra.reason, userid: d.player.user_id ?? undefined }); }}
  oncancel={() => (dialog = null)} />
<ConfirmDialog open={confirm !== null} title={confirm?.title ?? ''} message={confirm?.message ?? ''}
  confirmText="Confirm" variant={confirm?.action === 'whitelist_remove' ? 'warning' : 'danger'}
  onconfirm={() => { const c = confirm; confirm = null; if (c) void run(c.action, c.target); }}
  oncancel={() => (confirm = null)} />
