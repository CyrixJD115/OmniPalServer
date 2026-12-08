<script lang="ts">
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { formatBytes } from '$lib/utils';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { backupEvents, backupRunning, backupSettings, connectBackupWs, disconnectBackupWs } from '$stores/backup';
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

  type Tab = 'backups' | 'create' | 'schedule' | 'hooks' | 'activity';
  /** The two sources of the Backups tab: the game's own, and panel archives. */
  type Source = 'native' | 'archives';
  let tab = $state<Tab>('backups');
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
    void loadAll(mine);
  });
  onDestroy(() => disconnectBackupWs());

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

  const tabs = [
    { id: 'backups' as const, label: 'Backups', icon: Archive },
    { id: 'create' as const, label: 'Back up now', icon: Plus },
    { id: 'schedule' as const, label: 'Schedule', icon: CalendarClock },
    { id: 'hooks' as const, label: 'Hooks', icon: TerminalSquare },
    { id: 'activity' as const, label: 'Activity', icon: ScrollText },
  ];
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">Backups</h1>
      <div class="accent-divider mt-2 w-32"></div>
    </div>
    {#if $backupRunning}
      <span class="flex items-center gap-1.5 text-pal-300 text-xs uppercase tracking-wider"><span class="w-2 h-2 rounded-full bg-pal-500 animate-pulse"></span> Backup running</span>
    {/if}
  </div>

  <div class="grid grid-cols-2 lg:grid-cols-4 gap-3">
    <div class="card !p-3"><p class="text-[10px] uppercase tracking-wider text-deep-400">Palworld backups</p><p class="mt-1 text-xl font-bold font-mono text-strong">{native?.total ?? 0}</p></div>
    <div class="card !p-3"><p class="text-[10px] uppercase tracking-wider text-deep-400">Archives</p><p class="mt-1 text-xl font-bold font-mono text-strong">{backups.length}</p></div>
    <div class="card !p-3"><p class="text-[10px] uppercase tracking-wider text-deep-400">Storage used</p><p class="mt-1 text-xl font-bold font-mono text-strong">{formatBytes(totalBytes)}</p></div>
    <div class="card !p-3"><p class="text-[10px] uppercase tracking-wider text-deep-400">Newest</p>
      <p class="mt-1 text-sm font-semibold text-strong truncate" title={newest ? new Date(newest.at).toLocaleString() : ''}>{newest ? `${newest.label === 'Palworld' ? 'Palworld' : 'archive'}, ${new Date(newest.at).toLocaleString()}` : 'none'}</p></div>
  </div>

  <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px" role="tablist">
    {#each tabs as t (t.id)}
      <button role="tab" aria-selected={tab === t.id} onclick={() => (tab = t.id)}
              class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t flex items-center gap-1.5
                     {tab === t.id ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
        <t.icon size={12} /> {t.label}
      </button>
    {/each}
  </div>

  {#if tab === 'backups'}
    <div class="card">
      <div class="flex flex-wrap items-center gap-2 mb-3">
        <div class="flex border border-deep-600/40" role="tablist" aria-label="Backup source">
          <button role="tab" aria-selected={source === 'native'} onclick={() => (source = 'native')}
                  class="text-xs px-3 py-1.5 uppercase tracking-wider font-semibold flex items-center gap-1.5 transition-colors
                         {source === 'native' ? 'bg-pal-500/15 text-strong' : 'text-deep-400 hover:text-deep-200'}">
            <Database size={12} /> Palworld <span class="font-mono text-deep-400">{native?.total ?? 0}</span>
          </button>
          <button role="tab" aria-selected={source === 'archives'} onclick={() => (source = 'archives')}
                  class="text-xs px-3 py-1.5 uppercase tracking-wider font-semibold flex items-center gap-1.5 transition-colors border-l border-deep-600/40
                         {source === 'archives' ? 'bg-pal-500/15 text-strong' : 'text-deep-400 hover:text-deep-200'}">
            <Archive size={12} /> Archives <span class="font-mono text-deep-400">{backups.length}</span>
          </button>
        </div>
        {#if source === 'archives'}
          <select bind:value={filterKind} class="input w-36 text-xs py-1.5" aria-label="Kind">
            <option value="all">All kinds</option><option value="manual">Manual</option><option value="auto">Scheduled</option><option value="safety">Safety copies</option>
          </select>
        {/if}
        <button onclick={reloadAll} class="btn-ghost p-2" title="Refresh"><RefreshCw size={13} /></button>
        <span class="flex-1"></span>
        <button onclick={() => (trashOpen = true)} class="btn-ghost text-xs px-3 py-1.5 border border-deep-600/30 flex items-center gap-1"><Trash2 size={12} /> Trash</button>
        {#if can.create}<button onclick={() => (tab = 'create')} class="btn-primary text-xs px-3 py-1.5 flex items-center gap-1"><Plus size={12} /> Back up now</button>{/if}
      </div>

      {#if source === 'native'}
        {#if native && !native.enabled}
          <div class="flex items-start gap-2 p-3 mb-3 border border-amber-600/50 bg-amber-900/20 text-amber-200 text-xs">
            <TriangleAlert size={14} class="shrink-0 mt-0.5" />
            <span>Palworld's own backups are switched off for this server (<code class="font-mono">bIsUseBackupSaveData</code>). Turn them on in <a href="/properties" class="underline text-strong">World Settings</a>; the game then keeps a rolling ~7 days of snapshots by itself.</span>
          </div>
        {:else if native}
          <div class="flex items-start gap-2 p-3 mb-3 border border-deep-600/40 bg-deep-900/40 text-deep-300 text-xs leading-relaxed">
            <Info size={14} class="shrink-0 mt-0.5 text-pal-300" />
            <span>
              The game keeps these itself and prunes the old ones: 5 per 30 seconds, 6 per 10 minutes, 12 per hour and 7 per day, so the oldest is about a week old.
              {#if activeWorld}World <code class="font-mono text-deep-200">{activeWorld.name}</code>.{/if}
              Restore puts one back over the world; Export saves a compressed copy under <strong>Archives</strong> for keeping or downloading.
            </span>
          </div>
        {/if}
        {#if loading && !native}
          <div class="space-y-2">{#each [0, 1, 2] as j (j)}<div class="h-10 bg-deep-800/40 rounded animate-pulse"></div>{/each}</div>
        {:else}
          <NativeBackupTable backups={nativeList} enabled={native?.enabled ?? true} {restoring}
            canRestore={can.restore} canExport={can.create}
            onrestore={(b) => (restoreTarget = { kind: 'native', backup: b })}
            onexport={(b) => (exportTarget = b)} />
        {/if}
      {:else}
        {#if loading && backups.length === 0}
          <div class="space-y-2">{#each [0, 1, 2] as j (j)}<div class="h-10 bg-deep-800/40 rounded animate-pulse"></div>{/each}</div>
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
          <h2 class="card-header !mb-0">Before / after hooks</h2>
          {#if can.settings}<button onclick={saveHooks} class="btn-primary text-xs py-1.5 px-4">Save hooks</button>{/if}
        </div>
        <CommandEditor label="" before={cmdBefore} after={cmdAfter} onchange={(b, a) => { cmdBefore = b; cmdAfter = a; }} />
      </div>
      <div class="card text-xs space-y-2 text-deep-300 leading-relaxed">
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
        <button onclick={() => backupEvents.set([])} class="btn-ghost text-xs px-2 py-1 border border-deep-600/30">Clear</button>
      </div>
      <div class="h-96 overflow-y-auto terminal-surface p-3 font-mono text-xs space-y-0.5">
        {#each filteredEvents as ev, i (i)}
          {@const e = ev as Record<string, any>}
          <div class="flex gap-2">
            <span class="shrink-0 w-10 text-right {e.type === 'error' ? 'text-red-400' : e.type === 'done' ? 'text-teal-300' : e.type === 'progress' ? 'text-pal-300' : 'text-deep-400'}">{String(e.type).toUpperCase().slice(0, 4)}</span>
            {#if e.percent !== undefined}<span class="text-deep-400 shrink-0 w-10">{e.percent}%</span>{/if}
            <span class="text-deep-200 break-all">{e.line ?? e.message ?? e.phase ?? ''}</span>
          </div>
        {:else}
          <p class="text-deep-400 text-center py-8">No events yet. Run a backup to see its steps here.</p>
        {/each}
      </div>
    </div>
  {/if}
</div>

<TrashModal bind:open={trashOpen} canDelete={can.del} onchanged={reloadAll} />
<RestoreModal target={restoreTarget} busy={restoring} onconfirm={restore} oncancel={() => (restoreTarget = null)} />
<ExportModal target={exportTarget} canCreate={can.create} ondone={exported} oncancel={() => (exportTarget = null)} />
