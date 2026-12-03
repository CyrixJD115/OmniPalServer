<script lang="ts">
  /** Reason prompt for one player action (kick / ban). */
  import { X } from '@lucide/svelte';

  type PlayerAction = 'kick' | 'ban';

  let { action, target, busy = false, onsubmit, oncancel }: {
    action: PlayerAction | null;
    target: string;
    busy?: boolean;
    onsubmit: (extra: { reason?: string }) => void;
    oncancel: () => void;
  } = $props();

  let text = $state('');

  $effect(() => {
    action;
    text = '';
  });

  const meta = $derived.by(() => {
    switch (action) {
      case 'kick': return { title: `Kick ${target}`, label: 'Reason (one line, no quotes)', button: 'Kick', danger: true };
      case 'ban': return { title: `Ban ${target}`, label: 'Reason (recorded in the panel ledger)', button: 'Ban', danger: true };
      default: return null;
    }
  });

  function submit(e: Event) {
    e.preventDefault();
    if (!meta) return;
    onsubmit({ reason: text.trim() });
  }
</script>

{#if action && meta}
  <div class="fixed inset-0 z-50 flex items-center justify-center p-4 modal-backdrop" role="presentation"
       onclick={(e) => { if (e.target === e.currentTarget && !busy) oncancel(); }}
       onkeydown={(e) => e.key === 'Escape' && !busy && oncancel()}>
    <div class="card w-full max-w-md" role="dialog" aria-modal="true" aria-label={meta.title}>
      <div class="flex items-center justify-between mb-3">
        <h2 class="text-sm font-bold text-strong uppercase tracking-widest {meta.danger ? 'text-red-300' : ''}">{meta.title}</h2>
        <button type="button" class="btn-ghost p-1" onclick={oncancel} aria-label="Close" disabled={busy}><X size={14} /></button>
      </div>
      <label class="block text-xs">
        <span class="block text-deep-400 uppercase tracking-wider mb-1">{meta.label}</span>
        <input bind:value={text} class="input w-full" maxlength="200" />
      </label>
      <p class="text-[10px] text-deep-400 mt-2">
        Palworld identifies players by userId ({target.length >= 6 && target.startsWith('steam_') ? 'looked up from their history' : 'from the history'}); the action fails if they have never joined.
      </p>
      <div class="flex justify-end gap-2 mt-4">
        <button type="button" class="btn-ghost text-xs px-3 py-1.5" onclick={oncancel} disabled={busy}>Cancel</button>
        <button type="button" class="{meta.danger ? 'btn-danger' : 'btn-primary'} text-xs px-4 py-1.5" disabled={busy}
                onclick={() => submit(new Event('submit'))}>
          {busy ? 'Working…' : meta.button}
        </button>
      </div>
    </div>
  </div>
{/if}
