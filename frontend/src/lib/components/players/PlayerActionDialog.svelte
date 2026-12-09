<script lang="ts">
  /** Reason prompt for one player action (kick / ban). */
  import { X } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';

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

  const variant = $derived(meta?.danger ? 'btn btn-danger' : 'btn btn-primary');

  function submit() {
    if (!meta) return;
    onsubmit({ reason: text.trim() });
  }
</script>

{#if action && meta}
  <div class="modal-overlay" role="presentation"
       onclick={(e) => { if (e.target === e.currentTarget && !busy) oncancel(); }}
       onkeydown={(e) => e.key === 'Escape' && !busy && oncancel()}>
    <div class="card modal-panel max-w-md" role="dialog" aria-modal="true" aria-label={meta.title}>
      <div class="mb-3 flex items-center justify-between">
        <h2 class="text-surface-50 text-base leading-snug font-bold">{meta.title}</h2>
        <button type="button" class="btn btn-ghost btn-icon -mt-1 -mr-2" onclick={oncancel} aria-label="Close" disabled={busy}><X size={15} /></button>
      </div>
      <Field label={meta.label}>
        <input bind:value={text} class="input" maxlength="200" />
      </Field>
      <p class="hint mt-2">
        Palworld identifies players by userId ({target.length >= 6 && target.startsWith('steam_') ? 'looked up from their history' : 'from the history'}); the action fails if they have never joined.
      </p>
      <div class="mt-4 flex justify-end gap-2">
        <button type="button" class="btn btn-neutral btn-sm" onclick={oncancel} disabled={busy}>Cancel</button>
        <button type="button" class="btn btn-sm {variant}" disabled={busy} onclick={submit}>
          {busy ? 'Working…' : meta.button}
        </button>
      </div>
    </div>
  </div>
{/if}
