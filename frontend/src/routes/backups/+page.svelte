<script lang="ts">
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { formatBytes } from '$lib/utils';
  import { activeInstance, activeInstanceId, activePermissions } from '$stores/instances';
  import { backupEvents, latestBackupEvent, backupRunning, backupSettings, connectBackupWs, disconnectBackupWs } from '$stores/backup';
  import CommandEditor from '$lib/components/backups/CommandEditor.svelte';
  import BackupTable from '$lib/components/backups/BackupTable.svelte';
  import CreateBackupCard from '$lib/components/backups/CreateBackupCard.svelte';
  import ExportModal from '$lib/components/backups/ExportModal.svelte';
  import NativeBackupTable from '$lib/components/backups/NativeBackupTable.svelte';
  import ScheduleCard from '$lib/components/backups/ScheduleCard.svelte';
  import TrashModal from '$lib/components/backups/TrashModal.svelte';
  import RestoreModal from '$lib/components/backups/RestoreModal.svelte';
  import type { Backup, BackupKind, CommandEntry, NativeBackup, NativeBackups, RestoreTarget } from '$types/index';
  import { Archive, CalendarClock, Database, Info, ListChecks, Plus, RefreshCw, ScrollText, TerminalSquare, Trash2, TriangleAlert } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { tabId, tabHref } from '$lib/urlTabs';
  import StatTile from '$components/ui/StatTile.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import type { TabItem } from '$components/ui/types';
  import { ago } from '$lib/utils';

  type Tab = 'backups' | 'create' | 'schedule' | 'hooks' | 'activity';
  /** The two sources of the Backups tab: the game's own, and panel archives. */
  type Source = 'native' | 'archives';
  let source = $state<Source>('native');
  let backups = $state<Backup[]>([]);
  let native = $state<NativeBackups | null>(null);
  let filterKind = $state<'all' | BackupKind>('all');
  let loading = $state(true);
  let trashOpen = $state(false);
  let restoreTarget = $state<RestoreTarget | null>(null);
  let restoring = $state(false);
  let exportTarget = $state<NativeBackup | null>(null);
  let verifying = $state<string | null>(null);
  let cmdBefore = $state<CommandEntry[]>([]);
  let cmdAfter = $state<CommandEntry[]>([]);
  let logFilter = $state('');

  const can = $derived({
    create: $activePermissions.includes('BACKUPS_CREATE'),
    restore: $activePermissions.includes('BACKUPS_RESTORE'),
    del: $activePermissions.includes('BACKUPS_DELETE'),
    // Same rule as the server: INSTANCES_CONFIGURE on this instance (every
    // owner holds it, whatever their global role) or the legacy SETTINGS_EDIT.
    settings: $activePermissions.includes('INSTANCES_CONFIGURE') || $activePermissions.includes('SETTINGS_EDIT'),
  });

  // Everything here is instance-scoped; the epoch drops stale responses.
  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    backupEvents.set([]);
    latestBackupEvent.set(null);
    backupSettings.set(null);
    backupRunning.set(false);
    void loadAll(mine);
  });
  onDestroy(() => { epoch++; disconnectBackupWs(); });

  async function loadAll(mine: number) {
    loading = true;
    try {
      const [s] = await Promise.all([api.getBackupSettings()]);
      if (mine !== epoch) return;
      backupSettings.set(s);
      cmdBefore = s.pre_post?.before ?? [];
      cmdAfter = s.pre_post?.after ?? [];
      await Promise.all([loadBackups(), loadNative()]);
    } catch (e: any) {
      if (mine === epoch) addToast(`Failed to load backups: ${e.message}`, 'error');
    }
    if (mine !== epoch) return;
    loading = false;
    connectBackupWs();
  }

  async function loadBackups() {
    try { backups = (await api.listBackups()).backups; } catch { /* keep the last list */ }
  }

  async function loadNative() {
    try { native = await api.listNativeBackups(); } catch { /* keep the last list */ }
  }

  async function reloadAll() {
    await Promise.all([loadBackups(), loadNative()]);
  }

  // Refresh both lists when a job finishes (export, backup, restore).
  let lastDone = 0;
  $effect(() => {
    const events = $backupEvents;
    const done = events.filter((e) => e.type === 'done').length;
    if (done !== lastDone) { lastDone = done; void reloadAll(); }
  });

  // The game takes a new snapshot as often as every 30 seconds; keep the
  // list current while the tab is open and visible.
  $effect(() => {
    const timer = setInterval(() => {
      if (tab === 'backups' && source === 'native' && !document.hidden && !restoring) void loadNative();
    }, 30_000);
    return () => clearInterval(timer);
  });

  const nativeList = $derived(native?.backups ?? []);
  const activeWorld = $derived(native?.worlds.find((w) => w.active) ?? native?.worlds[0] ?? null);
  const shown = $derived(backups.filter((b) => filterKind === 'all' || b.kind === filterKind));
  const totalBytes = $derived(
    backups.reduce((a, b) => a + b.size_bytes, 0) + nativeList.reduce((a, b) => a + b.bytes, 0),
  );
  const newestNative = $derived(nativeList[0] ?? null);
  const newestArchive = $derived(backups[0] ?? null);
  const newest = $derived(
    newestNative && (!newestArchive || newestNative.created > newestArchive.modified) ? { at: newestNative.created, label: 'Palworld' } : newestArchive ? { at: newestArchive.modified, label: 'archive' } : null,
  );
  const unverified = $derived(backups.filter((b) => b.meta?.verified === false).length);

  async function del(b: Backup) {
    try {
      await api.deleteBackup(b.filename);
      await loadBackups();
      addToast('Moved to trash', 'info', 6000, {
        label: 'Undo',
        callback: async () => {
          try { await api.restoreFromTrash(b.filename); await loadBackups(); } catch (e: any) { addToast(`Undo failed: ${e.message}`, 'error'); }
        },
      });
    } catch (e: any) { addToast(`Delete failed: ${e.message}`, 'error'); }
  }

  async function verify(b: Backup) {
    verifying = b.filename;
    try {
      const r = await api.verifyBackup(b.filename);
      addToast(r.ok ? `Verified: ${r.entries} entries OK (${r.elapsed_ms} ms)` : `Verification failed: ${r.error}`, r.ok ? 'success' : 'error');
      await loadBackups();
    } catch (e: any) { addToast(`Verify failed: ${e.message}`, 'error'); }
    verifying = null;
  }

  async function download(b: Backup) {
    try { await api.downloadBackup(b.filename); } catch (e: any) { addToast(`Download failed: ${e.message}`, 'error'); }
  }

  async function restore(startAfter: boolean, extras: { restore_panel: boolean; restore_mods: boolean }) {
    if (!restoreTarget) return;
    restoring = true;
    try {
      const r = restoreTarget.kind === 'native'
        ? await api.restoreNativeBackup(restoreTarget.backup.id, startAfter)
        : await api.restoreBackup(restoreTarget.backup.filename, startAfter, extras);
      addToast(r.message, 'success');
      restoreTarget = null;
      await reloadAll();
    } catch (e: any) { addToast(`Restore failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error'); }
    restoring = false;
  }

  /** An export landed in the archives; take the user to it. */
  function exported(filename: string) {
    exportTarget = null;
    source = 'archives';
    addToast(`Saved as ${filename}`, 'success');
    void loadBackups();
  }

  async function saveHooks() {
    try {
      await api.updateBackupSettings({ pre_post: { before: cmdBefore, after: cmdAfter } });
      addToast('Hooks saved', 'success');
    } catch (e: any) { addToast(`Failed to save: ${e.message.replace(/^API Error \d+: /, '')}`, 'error'); }
  }

  const filteredEvents = $derived($backupEvents.filter((e) => !logFilter || e.type === logFilter));

  const tabs: TabItem<Tab>[] = [
    { id: 'backups', label: 'Backups', icon: Archive },
    { id: 'create', label: 'Back up now', icon: Plus },
    { id: 'schedule', label: 'Schedule', icon: CalendarClock },
    { id: 'hooks', label: 'Hooks', icon: TerminalSquare },
    { id: 'activity', label: 'Activity', icon: ScrollText },
  ];
  // `/backups?tab=schedule`
  const tab = $derived(tabId(page.url, tabs));
</script>

<div class="page">
  <PageHeader title="Backups" subtitle={$activeInstance?.name}>
    {#snippet actions()}
      {#if $backupRunning}
        <span class="chip chip-primary"><span class="bg-primary-400 h-1.5 w-1.5 animate-pulse rounded-full"></span> Backup running</span>
      {/if}
    {/snippet}
  </PageHeader>

  <div class="grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(13.5rem,1fr))]">
    <StatTile label="Palworld backups" value={native?.total ?? 0} hint="Kept by the game itself" />
    <StatTile label="Archives" value={backups.length} hint={unverified ? `${unverified} failed verification` : 'Made by the panel'} />
    <StatTile label="Storage used" value={formatBytes(totalBytes)} />
    <StatTile label="Newest" mono={false} value={newest ? ago(newest.at) : 'none'}
              hint={newest ? `${newest.label === 'Palworld' ? 'Palworld snapshot' : 'panel archive'} · ${new Date(newest.at).toLocaleString()}` : ''} />
  </div>

  <Tabs {tabs} param="tab" label="Backup views" />

  {#if tab === 'backups'}
    <div class="card">
      <div class="flex flex-wrap items-center gap-2 mb-3">
        <div class="pill-group" role="tablist" aria-label="Backup source">
          <button type="button" role="tab" aria-selected={source === 'native'} onclick={() => (source = 'native')}>
            <Database size={12} /> Palworld <span class="font-mono opacity-70">{native?.total ?? 0}</span>
          </button>
          <button type="button" role="tab" aria-selected={source === 'archives'} onclick={() => (source = 'archives')}>
            <Archive size={12} /> Archives <span class="font-mono opacity-70">{backups.length}</span>
          </button>
        </div>
        {#if source === 'archives'}
          <select bind:value={filterKind} class="input w-36 text-xs py-1.5" aria-label="Kind">
            <option value="all">All kinds</option><option value="manual">Manual</option><option value="auto">Scheduled</option><option value="safety">Safety copies</option>
          </select>
        {/if}
        <button onclick={reloadAll} class="btn btn-ghost btn-icon" title="Refresh"><RefreshCw size={13} /></button>
        <span class="flex-1"></span>
        <button onclick={() => (trashOpen = true)} class="btn btn-ghost border border-surface-600/30 flex items-center gap-1 btn-sm"><Trash2 size={12} /> Trash</button>
        {#if can.create}<button onclick={() => goto(tabHref(page.url, 'tab', 'create'), { keepFocus: true, noScroll: true })} class="btn btn-primary flex items-center gap-1 btn-sm"><Plus size={12} /> Back up now</button>{/if}
      </div>

      {#if source === 'native'}
        {#if native && !native.enabled}
          <Callout tone="warning">
            Palworld's own backups are switched off for this server (<code>bIsUseBackupSaveData</code>). Turn them on in
            <a href="/properties">World Settings</a>; the game then keeps a rolling ~7 days of snapshots by itself.
          </Callout>
        {:else if native}
          <Callout tone="info">
            The game keeps these itself and prunes the old ones: 5 per 30 seconds, 6 per 10 minutes, 12 per hour and 7 per day, so the oldest is about a week old.
            {#if activeWorld}World <code>{activeWorld.name}</code>.{/if}
            Restore puts one back over the world; Export saves a compressed copy under <b>Archives</b> for keeping or downloading.
          </Callout>
        {/if}
        {#if loading && !native}
          <div class="space-y-2">{#each [0, 1, 2] as j (j)}<div class="h-10 bg-surface-800/40 rounded animate-pulse"></div>{/each}</div>
        {:else}
          <NativeBackupTable backups={nativeList} enabled={native?.enabled ?? true} {restoring}
            canRestore={can.restore} canExport={can.create}
            onrestore={(b) => (restoreTarget = { kind: 'native', backup: b })}
            onexport={(b) => (exportTarget = b)} />
        {/if}
      {:else}
        {#if loading && backups.length === 0}
          <div class="space-y-2">{#each [0, 1, 2] as j (j)}<div class="h-10 bg-surface-800/40 rounded animate-pulse"></div>{/each}</div>
        {:else}
          <BackupTable backups={shown} canRestore={can.restore} canDelete={can.del} {verifying}
            ondownload={download} onrestore={(b) => (restoreTarget = { kind: 'archive', backup: b })} ondelete={del} onverify={verify} />
        {/if}
      {/if}
    </div>
  {:else if tab === 'create'}
    <CreateBackupCard canCreate={can.create} oncreated={reloadAll} />
  {:else if tab === 'schedule'}
    <ScheduleCard canEdit={can.settings} instanceId={$activeInstanceId} />
  {:else if tab === 'hooks'}
    <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
      <div class="card lg:col-span-2">
        <div class="flex items-center justify-between mb-3">
          <h2 class="card-header mb-0!">Before / after hooks</h2>
          {#if can.settings}<button onclick={saveHooks} class="btn btn-primary btn-sm">Save hooks</button>{/if}
        </div>
        <CommandEditor label="" before={cmdBefore} after={cmdAfter} onchange={(b, a) => { cmdBefore = b; cmdAfter = a; }} />
      </div>
      <div class="card text-xs space-y-2 text-surface-300 leading-relaxed">
        <h2 class="card-header flex items-center gap-2"><ListChecks size={14} /> Optional</h2>
        <p>Hooks run around “Back up now” and scheduled exports. When the server is running, the panel asks the game to save first (REST), then archives the save tree, even if a backup fails otherwise.</p>
        <p>Use hooks for extras: announce the backup in-game (<code>announce</code> → <code>Backing up…</code>), wait, or run a script inside the panel container (<code>command</code>, if enabled on this host).</p>
      </div>
    </div>
  {:else if tab === 'activity'}
    <div class="card">
      <div class="flex items-center gap-2 mb-3">
        <select bind:value={logFilter} class="input text-xs py-1.5 w-36" aria-label="Event type">
          <option value="">All events</option><option value="status">Status</option><option value="progress">Progress</option>
          <option value="output">Output</option><option value="done">Done</option><option value="error">Errors</option>
        </select>
        <span class="flex-1"></span>
        <button onclick={() => backupEvents.set([])} class="btn btn-ghost border border-surface-600/30 btn-sm">Clear</button>
      </div>
      <div class="h-96 overflow-y-auto terminal-surface p-3 font-mono text-xs space-y-0.5">
        {#each filteredEvents as ev, i (i)}
          {@const e = ev as Record<string, any>}
          <div class="flex gap-2">
            <span class="shrink-0 w-10 text-right {e.type === 'error' ? 'text-error-400' : e.type === 'done' ? 'text-success-300' : e.type === 'progress' ? 'text-primary-300' : 'text-muted'}">{String(e.type).toUpperCase().slice(0, 4)}</span>
            {#if e.percent !== undefined}<span class="text-muted shrink-0 w-10">{e.percent}%</span>{/if}
            <span class="text-surface-200 break-all">{e.line ?? e.message ?? e.phase ?? ''}</span>
          </div>
        {:else}
          <p class="text-muted text-center py-8">No events yet. Run a backup to see its steps here.</p>
        {/each}
      </div>
    </div>
  {/if}
</div>

<TrashModal bind:open={trashOpen} canDelete={can.del} onchanged={reloadAll} />
<RestoreModal target={restoreTarget} busy={restoring} onconfirm={restore} oncancel={() => (restoreTarget = null)} />
<ExportModal target={exportTarget} canCreate={can.create} ondone={exported} oncancel={() => (exportTarget = null)} />
