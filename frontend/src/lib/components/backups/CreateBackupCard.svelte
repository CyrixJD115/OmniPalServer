<script lang="ts">
  /** "Back up now", behind a button on the Backups tab: REST save, then
   *  archive the live save tree, with live progress from the backup event
   *  stream. */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { backupRunning, latestBackupEvent } from '$stores/backup';
  import { serverStatus } from '$stores/index';
  import { formatBytes } from '$lib/utils';
  import { DEFAULT_EXPORT_INCLUDE } from '$types/index';
  import type { ExportInclude } from '$types/index';
  import FolderBrowser from './FolderBrowser.svelte';
  import { Play, FolderOpen, Zap, Info } from '@lucide/svelte';

  let { canCreate, oncreated }: { canCreate: boolean; oncreated: () => void } = $props();

  let prefix = $state('');
  let compression = $state<'deflate' | 'store'>('deflate');
  let dryRun = $state(false);
  let verify = $state(true);
  let saveFirst = $state(true);
  let exportFolder = $state('');
  let folderOpen = $state(false);
  let creating = $state(false);
  let include = $state<ExportInclude>({ ...DEFAULT_EXPORT_INCLUDE });

  const running = $derived($serverStatus?.status === 'running');
  const ev = $derived($latestBackupEvent as (Record<string, any> | null));

  async function run() {
    creating = true;
    try {
      const r = await api.createBackup({
        tag: 'manual',
        prefix: prefix.trim() || undefined,
        compression,
        export_folder: exportFolder || undefined,
        dry_run: dryRun || undefined,
        verify,
        save_first: running ? saveFirst : undefined,
        ...include,
      });
      addToast(r.message ?? (r.success ? 'Backup complete' : 'Backup failed'), r.success ? 'success' : 'error');
      oncreated();
    } catch (e: any) {
      addToast(`Backup failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    creating = false;
  }
</script>

<div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
  <div class="card lg:col-span-2 space-y-3">
    <h2 class="card-header">What to include</h2>
    <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
      <label class="block text-xs">
        <span class="block text-muted uppercase tracking-wider mb-1">File name prefix</span>
        <input bind:value={prefix} class="input w-full text-xs py-1.5" placeholder="manual_backup" maxlength="48" />
      </label>
      <label class="block text-xs">
        <span class="block text-muted uppercase tracking-wider mb-1">Compression</span>
        <select bind:value={compression} class="input w-full text-xs py-1.5">
          <option value="deflate">Compressed (smaller, slower)</option>
          <option value="store">Stored (larger, fastest)</option>
        </select>
      </label>
      <div class="text-xs">
        <span class="block text-muted uppercase tracking-wider mb-1">Destination</span>
        <button onclick={() => (folderOpen = true)} class="btn btn-ghost border border-surface-600/30 flex items-center gap-1 min-w-0 btn-sm">
          <FolderOpen size={12} /> <span class="truncate">{exportFolder || 'Default folder'}</span>
        </button>
      </div>
    </div>
    <div>
      <span class="block text-muted uppercase tracking-wider mb-1.5 text-[10px]">Include</span>
      <div class="flex flex-wrap gap-x-5 gap-y-2 text-xs text-surface-300">
        <label class="flex items-center gap-2 cursor-pointer" title="PalWorldSettings.ini, Engine.ini, GameUserSettings.ini">
          <input type="checkbox" bind:checked={include.include_configs} class="accent-primary-500" /> Server settings</label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={include.include_whitelist_bans} class="accent-primary-500" /> Whitelist and bans</label>
        <label class="flex items-center gap-2 cursor-pointer" title="UE4SS, logic and native mods; can be large">
          <input type="checkbox" bind:checked={include.include_mods} class="accent-primary-500" /> Mods</label>
      </div>
    </div>
    <div class="flex flex-wrap gap-x-5 gap-y-2 text-xs text-surface-300">
      <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={verify} class="accent-primary-500" /> Verify after writing</label>
      <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={dryRun} class="accent-primary-500" /> Dry run (hooks only, no archive)</label>
      {#if running}
        <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={saveFirst} class="accent-primary-500" /> Save the world first (REST)</label>
      {/if}
    </div>
    <p class="flex items-start gap-2 text-[11px] text-muted leading-relaxed">
      {#if running}
        <Zap size={12} class="shrink-0 mt-0.5 text-warning-300" />
        <span>The server is running: the panel asks the game to save first, then archives the world and settings (every world; the game's own rolling <code>backup/</code> folders excluded). Players stay connected.</span>
      {:else}
        <Info size={12} class="shrink-0 mt-0.5" />
        <span>The server is stopped, so the save tree is copied as-is.</span>
      {/if}
    </p>
  </div>

  <div class="card space-y-3">
    <h2 class="card-header">Run</h2>
    <button onclick={run} disabled={!canCreate || creating || $backupRunning}
            class="btn btn-primary w-full flex items-center justify-center gap-2 text-sm py-2 disabled:opacity-40">
      <Play size={15} /> {creating || $backupRunning ? 'Backing up…' : dryRun ? 'Dry run' : 'Back up now'}
    </button>
    {#if ev && ($backupRunning || creating)}
      <div class="text-xs space-y-1.5">
        <div class="pal-progress w-full"><span style="width: {ev.percent ?? 0}%"></span></div>
        <div class="flex justify-between text-muted">
          <span>{ev.message ?? ev.phase ?? ''}</span>
          <span class="font-mono">{ev.percent ?? 0}%</span>
        </div>
        {#if ev.total_bytes}
          <p class="text-[10px] text-muted font-mono">{formatBytes(ev.done_bytes ?? 0)} / {formatBytes(ev.total_bytes)}</p>
        {/if}
      </div>
    {/if}
  </div>
</div>

<FolderBrowser open={folderOpen} current={exportFolder}
  onconfirm={(path) => { exportFolder = path; folderOpen = false; }}
  oncancel={() => (folderOpen = false)} />
