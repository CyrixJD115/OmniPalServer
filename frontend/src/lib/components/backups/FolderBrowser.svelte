<script lang="ts">
  import { api } from '$lib/api/client';
  import type { FolderEntry } from '$types/index';

  let { open = false, current = '', onconfirm, oncancel }: {
    open: boolean; current?: string; onconfirm: (path: string) => void; oncancel: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let base = $state(current);
  let dirs = $state<FolderEntry[]>([]);
  let loading = $state(false);

  $effect(() => {
    if (open) {
      base = current;
      loadDirs(current);
    }
  });

  async function loadDirs(path: string) {
    loading = true;
    try {
      const res = await api.listFolders(path || undefined);
      dirs = res.dirs;
      base = res.base;
    } catch {
      dirs = [];
    }
    loading = false;
  }

  function enterDir(entry: FolderEntry) {
    loadDirs(entry.path);
  }

  function goUp() {
    const parts = base.split('/').filter(Boolean);
    parts.pop();
    loadDirs(parts.join('/'));
  }
</script>

{#if open}
  <div class="fixed inset-0 z-50 flex items-center justify-center p-4 modal-bg"
       style="background: rgb(var(--color-overlay) / 0.85); backdrop-filter: blur(4px);"
       onclick={(e) => { if ((e.target as HTMLElement).classList.contains('modal-bg')) oncancel(); }}
       onkeydown={(e) => e.key === 'Escape' && oncancel()}
       role="dialog" aria-modal="true" tabindex="-1">
    <div class="bg-surface-900 border-2 border-surface-600/50 p-4 w-full max-w-md shadow-block-lg"
         style="box-shadow: inset 2px 2px 0 rgba(255,255,255,0.03), inset -1px -1px 0 rgba(0,0,0,0.3), 6px 6px 0 rgba(0,0,0,0.5);">
      <h2 class="text-sm font-bold text-surface-50 uppercase tracking-widest mb-1">Export Folder</h2>
      <p class="text-muted text-xs mb-3">Browse to select the backup export folder.</p>

      <div class="flex items-center gap-2 mb-2">
        <span class="text-muted text-xs">Path:</span>
        <span class="text-surface-200 text-xs font-mono truncate flex-1">/{base || '.'}</span>
        {#if base}
          <button onclick={goUp} class="btn btn-ghost rounded border border-surface-600/30 text-surface-300 hover:text-surface-100 btn-sm">&uarr; Up</button>
        {/if}
      </div>

      <div class="max-h-56 overflow-y-auto border border-surface-600/30 rounded p-2 bg-surface-800/40">
        {#if loading}
          <p class="text-muted text-xs text-center py-4">Loading...</p>
        {:else if dirs.length === 0}
          <p class="text-muted text-xs text-center py-4">No subdirectories.</p>
        {:else}
          {#each dirs as entry}
            <button
              onclick={() => enterDir(entry)}
              class="w-full text-left flex items-center gap-2 px-2 py-1.5 rounded hover:bg-surface-700/40 text-xs text-surface-200 transition"
            >
              <span class="text-primary-400 font-semibold">{entry.name}</span>
            </button>
          {/each}
        {/if}
      </div>

      <div class="flex gap-2 justify-end mt-4">
        <button onclick={oncancel} class="btn btn-neutral btn-sm">Cancel</button>
        <button onclick={() => onconfirm(base)} class="btn btn-ghost rounded border border-primary-500/40 text-primary-400 hover:bg-primary-500/10 btn-sm">
          Select &quot;/{base || '.'}&quot;
        </button>
      </div>
    </div>
  </div>
{/if}
