<script lang="ts">
  /** Backup archives with their metadata (live/offline, files, verification). */
  import type { Backup } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { Download, RotateCcw, Trash2, ShieldCheck, ShieldAlert, ShieldQuestion, Loader2, Zap, Clock, LifeBuoy } from '@lucide/svelte';

  let { backups, canRestore, canDelete, verifying, ondownload, onrestore, ondelete, onverify }: {
    backups: Backup[];
    canRestore: boolean;
    canDelete: boolean;
    verifying: string | null;
    ondownload: (b: Backup) => void;
    onrestore: (b: Backup) => void;
    ondelete: (b: Backup) => void;
    onverify: (b: Backup) => void;
  } = $props();

  function duration(ms: number): string {
    return ms < 1000 ? `${ms} ms` : ms < 60_000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`;
  }
  function when(iso: string): string {
    const d = new Date(iso);
    const mins = (Date.now() - d.getTime()) / 60_000;
    if (mins < 60) return `${Math.max(1, Math.round(mins))} min ago`;
    if (mins < 60 * 24) return `${Math.round(mins / 60)} h ago`;
    return d.toLocaleDateString();
  }
  const KIND_LABEL: Record<Backup['kind'], string> = { auto: 'scheduled', manual: 'manual', safety: 'safety copy' };
  const KIND_BADGE: Record<Backup['kind'], string> = { auto: 'chip chip-primary', manual: 'chip chip-success', safety: 'chip chip-warning' };
</script>

<div class="overflow-x-auto">
  <table class="w-full text-xs">
    <thead>
      <tr class="text-muted border-b border-surface-600/30 uppercase tracking-wider text-[10px]">
        <th class="text-left py-2 px-3 font-medium">Backup</th>
        <th class="text-left py-2 px-3 font-medium hidden md:table-cell">Details</th>
        <th class="text-right py-2 px-3 font-medium">Size</th>
        <th class="text-right py-2 px-3 font-medium">Created</th>
        <th class="text-right py-2 px-3 font-medium">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each backups as b (b.filename)}
        {@const m = b.meta}
        <tr class="border-b border-surface-700/20 hover:bg-surface-800/30">
          <td class="py-2 px-3 min-w-0">
            <p class="flex items-center gap-1.5 min-w-0">
              {#if b.kind === 'auto'}<Clock size={11} class="text-primary-300 shrink-0" />{/if}
              {#if b.kind === 'safety'}<LifeBuoy size={11} class="text-warning-300 shrink-0" />{/if}
              <span class="text-surface-50 font-medium truncate">{b.filename}</span>
              <span class="{KIND_BADGE[b.kind]} text-[8px]! py-0! px-1! shrink-0">{KIND_LABEL[b.kind]}</span>
            </p>
            {#if m?.source === 'native'}
              <p class="text-[10px] text-primary-300 truncate max-w-[22rem]" title={m.native_name ?? m.native ?? ''}>
                exported from Palworld backup {m.native_name?.split('/').pop() ?? ''}
              </p>
            {/if}
          </td>
          <td class="py-2 px-3 hidden md:table-cell">
            {#if m}
              <span class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] text-surface-300">
                {#if m.verified === true}
                  <span class="flex items-center gap-1 text-success-300" title="Every entry re-read and CRC-checked"><ShieldCheck size={11} />verified</span>
                {:else if m.verified === false}
                  <span class="flex items-center gap-1 text-error-300"><ShieldAlert size={11} />failed check</span>
                {:else}
                  <span class="flex items-center gap-1 text-muted"><ShieldQuestion size={11} />not verified</span>
                {/if}
                {#if m.live}<span class="flex items-center gap-1 text-warning-300" title="Taken while the server was running (REST save first)"><Zap size={10} />live</span>{/if}
                <span>{m.files.toLocaleString()} files</span>
                <span>{duration(m.duration_ms)}</span>
                {#if m.includes?.length}
                  <span class="text-muted" title={m.includes.join(', ')}>+ {m.includes.filter((i) => i !== 'configs').join(', ') || 'settings'}</span>
                {/if}
                {#if m.build_id}<span class="font-mono text-muted">build {m.build_id}</span>{/if}
              </span>
            {:else}
              <span class="text-[10px] text-muted">no metadata (older backup)</span>
            {/if}
          </td>
          <td class="py-2 px-3 text-right font-mono whitespace-nowrap">{formatBytes(b.size_bytes)}</td>
          <td class="py-2 px-3 text-right text-surface-300 whitespace-nowrap" title={new Date(b.modified).toLocaleString()}>{when(b.modified)}</td>
          <td class="py-2 px-3">
            <div class="flex justify-end gap-0.5">
              <button onclick={() => onverify(b)} class="btn btn-ghost btn-icon" title="Verify (re-read and CRC-check every file)" disabled={verifying !== null}>
                {#if verifying === b.filename}<Loader2 size={12} class="animate-spin" />{:else}<ShieldCheck size={12} />{/if}
              </button>
              <button onclick={() => ondownload(b)} class="btn btn-ghost btn-icon" title="Download"><Download size={12} /></button>
              {#if canRestore}<button onclick={() => onrestore(b)} class="btn btn-ghost btn-icon text-success-300" title="Restore this backup"><RotateCcw size={12} /></button>{/if}
              {#if canDelete}<button onclick={() => ondelete(b)} class="btn btn-ghost btn-icon text-error-400" title="Move to trash"><Trash2 size={12} /></button>{/if}
            </div>
          </td>
        </tr>
      {:else}
        <tr><td colspan="5" class="text-center py-10 text-muted">No archives yet. Use “Back up now”, or export one of Palworld's backups.</td></tr>
      {/each}
    </tbody>
  </table>
</div>
