<script lang="ts">
  /**
   * Toasts in PalStudio's style: a solid status colour with its own glow,
   * white text, and an optional action. Anchored bottom-right.
   */
  import { toasts, dismissToast, type Toast } from '$stores/toast';
  import { X } from '@lucide/svelte';

  let visibleToasts = $state<Toast[]>([]);
  toasts.subscribe((t) => { visibleToasts = t; });

  const TONE: Record<Toast['type'], string> = {
    success: 'bg-success-700/90 border-success-600/50 shadow-glow-toxic-sm',
    error: 'bg-error-700/90 border-error-600/50 shadow-glow-red',
    info: 'bg-surface-800/95 border-surface-600/70 shadow-block',
  };
</script>

<div class="fixed right-4 bottom-4 z-[9999] flex max-w-sm flex-col gap-2" aria-live="polite">
  {#each visibleToasts as toast (toast.id)}
    <div class="pal-toast pointer-events-auto flex items-start gap-3 rounded-md border p-3.5 text-sm backdrop-blur-sm animate-slide-up {TONE[toast.type]} {toast.type === 'info' ? 'text-surface-50' : 'text-white'}">
      <span class="min-w-0 flex-1 break-words {toast.type === 'info' ? '' : 'font-semibold'}">{toast.message}</span>
      {#if toast.action}
        <button type="button" onclick={() => { toast.action!.callback(); dismissToast(toast.id); }}
                class="shrink-0 rounded-sm border px-2 py-0.5 text-xs font-semibold tracking-wider uppercase hover:bg-white/15
                       {toast.type === 'info' ? 'border-surface-500' : 'border-white/40'}">
          {toast.action.label}
        </button>
      {/if}
      <button type="button" onclick={() => dismissToast(toast.id)} aria-label="Dismiss"
              class="-mt-0.5 shrink-0 rounded-sm p-0.5 hover:bg-white/15">
        <X size={14} />
      </button>
    </div>
  {/each}
</div>
