<script lang="ts">
  /**
   * Delete-instance confirmation modal with the keep-files-on-disk option,
   * two-way bound so the page's remove action sees the same flag.
   */
  import { Trash2 } from '@lucide/svelte';
  import type { Instance } from '$types/index';

  let { instance, keepData = $bindable(false), onremove, onclose }: {
    instance: Instance;
    keepData: boolean;
    onremove: () => void;
    onclose: () => void;
  } = $props();
</script>

<div class="modal-overlay" role="dialog" aria-modal="true" tabindex="-1"
     onclick={(e) => { if (e.target === e.currentTarget) onclose(); }}
     onkeydown={(e) => { if (e.key === 'Escape') onclose(); }}>
  <div class="card modal-panel max-w-sm">
    <h2 class="text-sm font-bold text-surface-50 uppercase tracking-wider mb-2">Delete {instance.name}?</h2>
    <p class="text-xs text-surface-300 mb-3">
      The instance is stopped and removed from the panel. This cannot be undone.
    </p>
    <label class="flex items-center gap-2 text-xs text-surface-300 mb-4">
      <input type="checkbox" bind:checked={keepData} />
      Keep files on disk (worlds, backups, logs stay under the data directory)
    </label>
    <div class="flex justify-end gap-2">
      <button onclick={onclose} class="btn btn-neutral btn-sm">Cancel</button>
      <button onclick={onremove} class="btn btn-danger flex items-center gap-1.5 btn-sm"><Trash2 size={12} /> Delete</button>
    </div>
  </div>
</div>
