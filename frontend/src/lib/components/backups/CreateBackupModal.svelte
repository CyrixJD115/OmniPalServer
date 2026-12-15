<script lang="ts">
  /** "Back up now" as a dialog, opened from a button on the Backups tab.
   *  It stays open while the archive is written so the form can show its
   *  progress, and starts from the defaults every time it opens. */
  import CreateBackupCard from './CreateBackupCard.svelte';
  import { X } from '@lucide/svelte';

  let { open = false, canCreate = true, ondone, oncancel }: {
    open?: boolean;
    canCreate?: boolean;
    /** The run finished; the form has already reported how it went. */
    ondone: () => void;
    oncancel: () => void;
  } = $props();
</script>

{#if open}
  <div class="modal-overlay" role="dialog" aria-modal="true" aria-label="Back up now" tabindex="-1"
       onclick={(e) => { if (e.target === e.currentTarget) oncancel(); }}
       onkeydown={(e) => { if (e.key === 'Escape') oncancel(); }}>
    <div class="modal-panel max-w-4xl">
      <div class="mb-3 flex items-center justify-between">
        <h2 class="text-surface-50 text-sm font-bold tracking-widest uppercase">Back up now</h2>
        <button type="button" class="btn btn-ghost btn-icon" onclick={oncancel} aria-label="Close"><X size={14} /></button>
      </div>
      <CreateBackupCard {canCreate} oncreated={ondone} />
    </div>
  </div>
{/if}
