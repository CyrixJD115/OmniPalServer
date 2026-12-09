<script lang="ts">
  /** Confirm a restore: a panel archive or one of Palworld's own backups. */
  import type { RestoreTarget } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { TriangleAlert, X, Loader2 } from '@lucide/svelte';

  let { target, busy = false, onconfirm, oncancel }: {
    target: RestoreTarget | null;
    busy?: boolean;
    onconfirm: (startAfter: boolean, extras: { restore_panel: boolean; restore_mods: boolean }) => void;
    oncancel: () => void;
  } = $props();

  let startAfter = $state(true);
  let restorePanel = $state(true);
  let restoreMods = $state(true);
  let typed = $state('');

  function leaf(name: string): string {
    return name.split('/').pop() ?? name;
  }

  // Archives may carry more than the save tree; show only what is inside.
  const includes = $derived(
    target?.kind === 'archive' ? (target.backup.meta?.includes ?? null) : null,
  );
  const hasPanel = $derived(includes?.includes('whitelist_bans') ?? false);
  const hasMods = $derived(includes?.includes('mods') ?? false);
  /** What the user types to confirm. */
  const confirmName = $derived(
    target ? (target.kind === 'archive' ? target.backup.filename : leaf(target.backup.name)) : '',
  );
  const label = $derived(
    target
      ? target.kind === 'archive'
        ? target.backup.filename
        : `${leaf(target.backup.name)} (${target.backup.world})`
      : '',
  );
  const size = $derived(target ? (target.kind === 'archive' ? target.backup.size_bytes : target.backup.bytes) : 0);
  const created = $derived(target ? (target.kind === 'archive' ? target.backup.modified : target.backup.created) : '');
  const levelOnly = $derived(target?.kind === 'native' && target.backup.kind === 'level_only');
  const failedCheck = $derived(target?.kind === 'archive' && target.backup.meta?.verified === false);

  $effect(() => {
    target;
    typed = '';
    startAfter = true;
    restorePanel = true;
    restoreMods = true;
  });
</script>

{#if target}
  <div class="modal-overlay" role="dialog" aria-modal="true" aria-label="Restore backup" tabindex="-1"
       onclick={(e) => { if (e.target === e.currentTarget && !busy) oncancel(); }}
       onkeydown={(e) => { if (e.key === 'Escape' && !busy) oncancel(); }}>
    <div class="card modal-panel max-w-lg border-warning-600/50 space-y-3 text-xs">
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-bold text-surface-50 uppercase tracking-widest">Restore backup</h2>
        <button class="btn btn-ghost btn-icon" onclick={oncancel} disabled={busy} aria-label="Close"><X size={14} /></button>
      </div>
      <p class="text-surface-200 break-words">
        {#if target.kind === 'native'}
          Copy Palworld's backup <code class="font-mono bg-surface-800/60 px-1">{leaf(target.backup.name)}</code>
          back over the world <code class="font-mono bg-surface-800/60 px-1">{target.backup.world}</code>
        {:else}
          Restore the save tree from <code class="font-mono bg-surface-800/60 px-1">{target.backup.filename}</code>
        {/if}
        ({formatBytes(size)}, {new Date(created).toLocaleString()}).
      </p>
      {#if levelOnly}
        <p class="text-warning-300">This is a world-only snapshot: just Level.sav is replaced and player files stay as they are.</p>
      {/if}
      {#if failedCheck}
        <p class="text-error-300">This archive failed verification; restoring it may not work.</p>
      {/if}

      {#if target.kind === 'archive' && (hasPanel || hasMods)}
        <div>
          <p class="text-[10px] uppercase tracking-wider text-muted mb-1.5">Also restore</p>
          <div class="space-y-1.5 text-surface-200">
            {#if hasPanel}
              <label class="flex items-center gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={restorePanel} class="accent-primary-500" disabled={busy} />
                <span>Whitelist and bans <span class="text-muted">— newer entries are replaced by the archived ones</span></span>
              </label>
            {/if}
            {#if hasMods}
              <label class="flex items-center gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={restoreMods} class="accent-primary-500" disabled={busy} />
                <span>Mods <span class="text-muted">— mods added since this archive are put aside</span></span>
              </label>
            {/if}
          </div>
        </div>
      {/if}

      <div class="flex items-start gap-2 p-2 border border-warning-700/50 bg-warning-900/20 text-warning-200">
        <TriangleAlert size={14} class="shrink-0 mt-0.5" />
        <span>The server is stopped first. Before anything is replaced, the panel archives the current save (it appears under <strong>Archives</strong>), so a bad restore can be undone. Palworld's other backups are never removed.</span>
      </div>

      <label class="flex items-center gap-2 cursor-pointer text-surface-200">
        <input type="checkbox" bind:checked={startAfter} class="accent-primary-500" disabled={busy} /> Start the server after restoring
      </label>
      <label class="block text-surface-300">Type the name to confirm
        <input class="input w-full mt-1 text-xs" bind:value={typed} placeholder={confirmName} disabled={busy} autocomplete="off" spellcheck="false" />
      </label>
      <p class="font-mono text-[10px] text-muted break-all select-all">{label}</p>
      <div class="modal-footer">
        <button onclick={oncancel} class="btn btn-neutral btn-sm" disabled={busy}>Cancel</button>
        <button onclick={() => onconfirm(startAfter, { restore_panel: restorePanel, restore_mods: restoreMods })}
                disabled={busy || typed.trim() !== confirmName}
                class="btn btn-danger flex items-center gap-1.5 disabled:opacity-40 btn-sm">
          {#if busy}<Loader2 size={12} class="animate-spin" />{/if}
          {busy ? 'Restoring…' : 'Restore'}
        </button>
      </div>
    </div>
  </div>
{/if}
