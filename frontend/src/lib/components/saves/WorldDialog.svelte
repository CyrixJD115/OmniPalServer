<script lang="ts">
  /**
   * Confirm loading another world, or name and set up a new one. Both stop
   * a running server, so the dialog says who is online and what happens.
   */
  import { api } from '$lib/api/client';
  import { worldName } from '$lib/worlds';
  import { playersHint } from '$stores/index';
  import type { SaveWorld, ServerStatus } from '$types/index';
  import Field from '$components/ui/Field.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import { X, Loader2 } from '@lucide/svelte';

  let { target, current, ondone, oncancel }: {
    /** The world to load, 'new' for a new one, null when closed. */
    target: SaveWorld | 'new' | null;
    /** Display name of the world the server loads now. */
    current: string | null;
    ondone: (message: string) => void;
    oncancel: () => void;
  } = $props();

  let name = $state('');
  let startAfter = $state(false);
  let status = $state<ServerStatus | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const isNew = $derived(target === 'new');
  const up = $derived(status !== null && !['stopped', 'crashed'].includes(status.status));

  $effect(() => {
    if (!target) return;
    name = '';
    error = null;
    status = null;
    startAfter = false;
    const opened = target;
    api.getServerStatus().then((s) => {
      if (target !== opened) return;
      status = s;
      startAfter = !['stopped', 'crashed'].includes(s.status);
    }).catch((e: Error) => { if (target === opened) error = `Could not read the server status: ${e.message}`; });
  });

  async function confirm() {
    if (!target || busy || !status) return;
    busy = true;
    error = null;
    try {
      const r = target === 'new' ? await api.createWorld(name.trim(), startAfter) : await api.switchWorld(target.id, startAfter);
      ondone(r.message);
    } catch (e: any) {
      error = e.message.replace(/^API Error \d+: /, '');
    }
    busy = false;
  }
  const close = () => { if (!busy) oncancel(); };
</script>

{#if target}
  <div class="modal-overlay" role="dialog" aria-modal="true" aria-label={isNew ? 'New world' : 'Switch world'} tabindex="-1"
       onclick={(e) => { if (e.target === e.currentTarget) close(); }}
       onkeydown={(e) => { if (e.key === 'Escape') close(); }}>
    <form class="card modal-panel max-w-lg space-y-3 text-xs" onsubmit={(e) => { e.preventDefault(); void confirm(); }}>
      <div class="flex items-center justify-between gap-3">
        <h2 class="text-base font-bold text-surface-50 break-words min-w-0">
          {target === 'new' ? 'New world' : `Switch to ${worldName(target)}`}
        </h2>
        <button type="button" class="btn btn-ghost btn-icon" onclick={close} disabled={busy} aria-label="Close"><X size={14} /></button>
      </div>

      {#if isNew}
        <Field label="World name" hint="Only shown in this panel. You can change it later.">
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input w-full text-sm" bind:value={name} maxlength="60" placeholder="Event week 1" disabled={busy} autofocus autocomplete="off" />
        </Field>
      {/if}

      {#if up}
        <Callout tone="warning">
          The server is running{status?.players_online ? `. ${playersHint(status.players_online)}` : ''}. It is saved and stopped first.
        </Callout>
      {/if}

      <ul class="list-disc pl-4 space-y-1 text-surface-200">
        {#if current}<li><b>{current}</b> is kept. A safety copy goes to Backups, under Archives.</li>{/if}
        {#if isNew}
          <li>The new world starts with a copy of the current World Settings. Changes you make later stay with it.</li>
          <li>The game creates the world the first time the server starts.</li>
        {:else}
          <li>World Settings are swapped too: each world has its own. A world loaded for the first time gets a copy of the current ones.</li>
        {/if}
        <li>Mods, whitelist, bans and Engine.ini are shared by all worlds.</li>
      </ul>

      <label class="flex items-center gap-2 cursor-pointer text-surface-200">
        <input type="checkbox" bind:checked={startAfter} class="accent-primary-500" disabled={busy || !status} />
        Start the server afterwards
      </label>

      {#if error}<Callout tone="danger">{error}</Callout>{/if}

      <div class="modal-footer">
        <button type="button" onclick={close} class="btn btn-neutral btn-sm" disabled={busy}>Cancel</button>
        <button type="submit" disabled={busy || !status || (isNew && !name.trim())} class="btn btn-primary btn-sm gap-1.5 disabled:opacity-40">
          {#if busy}<Loader2 size={12} class="animate-spin" />{/if}
          {busy ? (up ? 'Stopping and switching…' : 'Switching…') : isNew ? 'Create world' : 'Switch world'}
        </button>
      </div>
    </form>
  </div>
{/if}
