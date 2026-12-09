<script lang="ts">
  /** Export one of Palworld's own backups as a portable archive. */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { backupRunning, latestBackupEvent } from '$stores/backup';
  import { formatBytes } from '$lib/utils';
  import { DEFAULT_EXPORT_INCLUDE } from '$types/index';
  import type { NativeBackup, ExportInclude } from '$types/index';
  import FolderBrowser from './FolderBrowser.svelte';
  import { Archive, X, Zap, Info } from '@lucide/svelte';

  let { target, canCreate = true, ondone, oncancel }: {
    target: NativeBackup | null;
    canCreate?: boolean;
    /** The export finished; the argument is the new archive's file name. */
    ondone: (filename: string) => void;
    oncancel: () => void;
  } = $props();

  let include = $state<ExportInclude>({ ...DEFAULT_EXPORT_INCLUDE });
  let compression = $state<'deflate' | 'store'>('deflate');
  let verify = $state(true);
  let exportFolder = $state('');
  let folderOpen = $state(false);
  let busy = $state(false);

  const ev = $derived($latestBackupEvent as (Record<string, any> | null));

  // Every new target starts from the defaults.
  $effect(() => {
    target;
    include = { ...DEFAULT_EXPORT_INCLUDE };
    compression = 'deflate';
    verify = true;
    exportFolder = '';
    busy = false;
  });

  function leaf(name: string): string {
    return name.split('/').pop() ?? name;
  }

  async function run() {
    if (!target) return;
    busy = true;
    try {
      const r = await api.exportNativeBackup(target.id, {
        compression,
        verify,
        export_folder: exportFolder || undefined,
        ...include,
      });
      if (r.success && r.filename) {
        addToast(`Exported as ${r.filename}`, 'success');
        ondone(r.filename);
      } else {
        addToast(r.message ?? 'Export failed', 'error');
      }
    } catch (e: any) {
      addToast(`Export failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    busy = false;
  }
</script>

{#if target}
  <div class="modal-overlay" role="dialog" aria-modal="true" aria-label="Export Palworld backup" tabindex="-1"
       onclick={(e) => { if (e.target === e.currentTarget && !busy) oncancel(); }}
       onkeydown={(e) => { if (e.key === 'Escape' && !busy) oncancel(); }}>
    <div class="card modal-panel max-w-lg space-y-3 text-xs">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-bold text-surface-50 uppercase tracking-widest">Export Palworld backup</h2>
        <button class="btn btn-ghost btn-icon" onclick={oncancel} disabled={busy} aria-label="Close"><X size={14} /></button>
      </div>

      <p class="text-surface-200">
        <code class="font-mono bg-surface-800/60 px-1">{leaf(target.name)}</code>
        ({formatBytes(target.bytes)}, {new Date(target.created).toLocaleString()}) is copied into a
        compressed archive under <strong>Archives</strong>, where it can be downloaded or restored.
      </p>

      <div>
        <p class="text-[10px] uppercase tracking-wider text-muted mb-1.5">Include</p>
        <div class="space-y-1.5 text-surface-200">
          <label class="flex items-start gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={include.include_configs} class="accent-primary-500 mt-0.5" />
            <span>Server settings <span class="text-muted">— PalWorldSettings.ini, Engine.ini, GameUserSettings.ini</span></span>
          </label>
          <label class="flex items-start gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={include.include_whitelist_bans} class="accent-primary-500 mt-0.5" />
            <span>Whitelist and bans</span>
          </label>
          <label class="flex items-start gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={include.include_mods} class="accent-primary-500 mt-0.5" />
            <span>Mods <span class="text-muted">— UE4SS, logic and native; can be large</span></span>
          </label>
        </div>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <label class="block">
          <span class="block text-muted uppercase tracking-wider mb-1">Compression</span>
          <select bind:value={compression} class="input w-full text-xs py-1.5">
            <option value="deflate">Compressed (smaller, slower)</option>
            <option value="store">Stored (larger, fastest)</option>
          </select>
        </label>
        <div>
          <span class="block text-muted uppercase tracking-wider mb-1">Destination</span>
          <button onclick={() => (folderOpen = true)} class="btn btn-ghost border border-surface-600/30 flex items-center gap-1 min-w-0 w-full btn-sm">
            <Archive size={12} /> <span class="truncate">{exportFolder || 'Default folder'}</span>
          </button>
        </div>
      </div>

      <label class="flex items-center gap-2 cursor-pointer text-surface-200">
        <input type="checkbox" bind:checked={verify} class="accent-primary-500" /> Verify the archive after writing
      </label>

      <p class="flex items-start gap-2 text-[11px] text-muted leading-relaxed">
        <Info size={12} class="shrink-0 mt-0.5" />
        <span>The world save is always included. The game keeps this snapshot where it is; exporting only copies it.</span>
      </p>

      {#if busy && ev}
        <div class="space-y-1.5" role="status">
          <div class="pal-progress w-full"><span style="width: {ev.percent ?? 0}%"></span></div>
          <div class="flex justify-between text-muted">
            <span>{ev.message ?? ev.phase ?? ''}</span>
            <span class="font-mono">{ev.percent ?? 0}%</span>
          </div>
        </div>
      {/if}

      <div class="modal-footer">
        <button onclick={oncancel} class="btn btn-neutral btn-sm" disabled={busy}>Cancel</button>
        <button onclick={run} disabled={!canCreate || busy || $backupRunning}
                class="btn btn-primary flex items-center gap-1.5 disabled:opacity-40 btn-sm">
          <Zap size={12} /> {busy ? 'Exporting…' : 'Export'}
        </button>
      </div>
    </div>
  </div>
{/if}

<FolderBrowser open={folderOpen} current={exportFolder}
  onconfirm={(path) => { exportFolder = path; folderOpen = false; }}
  oncancel={() => (folderOpen = false)} />
