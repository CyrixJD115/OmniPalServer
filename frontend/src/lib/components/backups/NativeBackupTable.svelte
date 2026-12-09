<script lang="ts">
  /** Palworld's own rolling backups: restore one in place or export it. */
  import type { NativeBackup } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { Archive, RotateCcw, Loader2 } from '@lucide/svelte';

  let { backups, enabled = true, loading = false, canRestore, canExport, restoring = false, onrestore, onexport }: {
    backups: NativeBackup[];
    /** Whether the game's own backups are switched on. */
    enabled?: boolean;
    loading?: boolean;
    canRestore: boolean;
    canExport: boolean;
    restoring: boolean;
    onrestore: (b: NativeBackup) => void;
    onexport: (b: NativeBackup) => void;
  } = $props();

  function leaf(name: string): string {
    return name.split('/').pop() ?? name;
  }
  function when(iso: string): string {
    const d = new Date(iso);
    const mins = (Date.now() - d.getTime()) / 60_000;
    if (mins < 1) return 'just now';
    if (mins < 60) return `${Math.round(mins)} min ago`;
    if (mins < 60 * 24) return `${Math.round(mins / 60)} h ago`;
    return d.toLocaleDateString();
  }
</script>

<div class="overflow-x-auto">
  <table class="w-full text-xs">
    <thead>
      <tr class="text-muted border-b border-surface-600/30 uppercase tracking-wider text-[10px]">
        <th class="text-left py-2 px-3 font-medium">Backup</th>
        <th class="text-left py-2 px-3 font-medium hidden sm:table-cell">World</th>
        <th class="text-left py-2 px-3 font-medium">Type</th>
        <th class="text-right py-2 px-3 font-medium">Size</th>
        <th class="text-right py-2 px-3 font-medium">Created</th>
        <th class="text-right py-2 px-3 font-medium">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each backups as b (b.id)}
        <tr class="border-b border-surface-700/20 hover:bg-surface-800/30">
          <td class="py-2 px-3 min-w-0">
            <p class="font-mono text-surface-50">{leaf(b.name)}</p>
            <p class="font-mono text-[10px] text-muted truncate max-w-[20rem]" title={b.id}>{b.id}</p>
          </td>
          <td class="py-2 px-3 hidden sm:table-cell whitespace-nowrap">
            <span class="font-mono text-surface-300" title={b.world}>{b.world.length > 14 ? `${b.world.slice(0, 12)}…` : b.world}</span>
            {#if b.active}<span class="ml-1.5 chip chip-success text-[8px]! py-0! px-1!">active</span>{/if}
          </td>
          <td class="py-2 px-3 whitespace-nowrap">
            {#if b.kind === 'world'}
              <span class="text-surface-300" title="Level.sav plus every player file">Full world</span>
            {:else}
              <span class="text-warning-300" title="An older format: only Level.sav was copied, so restoring it leaves player files untouched">World only</span>
            {/if}
          </td>
          <td class="py-2 px-3 text-right font-mono whitespace-nowrap">
            {formatBytes(b.bytes)}
            <span class="text-muted text-[10px] block">{b.files} files</span>
          </td>
          <td class="py-2 px-3 text-right text-surface-300 whitespace-nowrap" title={new Date(b.created).toLocaleString()}>{when(b.created)}</td>
          <td class="py-2 px-3">
            <div class="flex justify-end gap-0.5">
              {#if canExport && b.kind === 'world'}
                <button onclick={() => onexport(b)} class="btn btn-ghost btn-icon" title="Export as a compressed archive (with settings)"><Archive size={12} /></button>
              {/if}
              {#if canRestore}
                <button onclick={() => onrestore(b)} class="btn btn-ghost btn-icon text-success-300" title="Restore this backup over the world" disabled={restoring}>
                  {#if restoring}<Loader2 size={12} class="animate-spin" />{:else}<RotateCcw size={12} />{/if}
                </button>
              {/if}
            </div>
          </td>
        </tr>
      {:else}
        <tr>
          <td colspan="6" class="text-center py-10 text-muted">
            {#if loading}
              Loading…
            {:else if !enabled}
              Palworld's own backups are switched off for this server.
            {:else}
              No Palworld backups yet. The game writes them while the server is running.
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
