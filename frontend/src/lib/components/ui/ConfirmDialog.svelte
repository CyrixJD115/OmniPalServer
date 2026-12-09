<script lang="ts">
  /**
   * A modal question with one confirm button. `variant` colours it: danger
   * (the default, for destructive actions), primary, or warning.
   */
  import { X } from '@lucide/svelte';

  let { open = false, title = 'Confirm', message = '', confirmText = 'Confirm', cancelText = 'Cancel',
        variant = 'danger', onconfirm, oncancel }: {
    open: boolean; title?: string; message?: string; confirmText?: string; cancelText?: string;
    variant?: 'danger' | 'primary' | 'warning'; onconfirm: () => void; oncancel?: () => void;
  } = $props();

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') oncancel?.();
  }
</script>

<svelte:window onkeydown={open ? handleKeyDown : undefined} />

{#if open}
  <div class="modal-overlay" onclick={(e) => { if (e.target === e.currentTarget) oncancel?.(); }}
       onkeydown={handleKeyDown} role="dialog" aria-modal="true" aria-label={title} tabindex="-1">
    <div class="card modal-panel max-w-sm" role="none">
      <div class="flex items-start justify-between gap-3">
        <h2 class="text-surface-50 text-base leading-snug font-bold">{title}</h2>
        <button type="button" class="btn btn-ghost btn-icon -mt-1 -mr-2" onclick={() => oncancel?.()} aria-label="Close">
          <X size={15} />
        </button>
      </div>

      {#if message}
        <p class="text-surface-200 mt-2 mb-5 text-sm leading-relaxed">{message}</p>
      {/if}

      <div class="flex justify-end gap-2">
        <button type="button" onclick={() => oncancel?.()} class="btn btn-neutral btn-sm">{cancelText}</button>
        <button type="button" onclick={() => onconfirm?.()}
                class="btn btn-sm {variant === 'danger' ? 'btn btn-danger' : variant === 'warning' ? 'btn btn-warning' : 'btn btn-primary'}">
          {confirmText}
        </button>
      </div>
    </div>
  </div>
{/if}
