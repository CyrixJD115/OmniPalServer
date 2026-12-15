<script lang="ts">
  /**
   * What a running Steam job (update or sign-in) is waiting for: a QR code
   * to scan with the Steam app, a Steam Guard code to type, or a sign-in to
   * approve on the phone.
   */
  import { KeyRound, Smartphone } from '@lucide/svelte';
  import QrCode from './QrCode.svelte';
  import type { SteamPrompt } from '$types/index';

  let { prompt, oncode, disabled = false }: {
    prompt: SteamPrompt;
    oncode: (code: string) => Promise<void> | void;
    disabled?: boolean;
  } = $props();

  let code = $state('');
  let sending = $state(false);

  async function send(e: Event) {
    e.preventDefault();
    const c = code.trim();
    if (!c) return;
    sending = true;
    try {
      await oncode(c);
      code = '';
    } finally {
      sending = false;
    }
  }
</script>

<div class="border-primary-500/40 bg-primary-500/5 rounded border px-4 py-3">
  {#if prompt.kind === 'qr' && prompt.qr?.length}
    <div class="flex flex-wrap items-center gap-4">
      <QrCode rows={prompt.qr} />
      <div class="min-w-0 flex-1 space-y-2 text-sm">
        <p class="text-surface-50 font-semibold flex items-center gap-2"><Smartphone size={14} /> Scan with the Steam app</p>
        <ol class="text-surface-300 list-decimal space-y-1 pl-5 text-xs">
          <li>Open the Steam app on your phone.</li>
          <li>Tap the Steam Guard tab (the shield), then <em>Scan a QR code</em>.</li>
          <li>Point the camera here and approve the sign-in.</li>
        </ol>
        <p class="hint">The code refreshes by itself about every 30 seconds. No password is typed into the panel.</p>
      </div>
    </div>
  {:else if prompt.kind === 'code'}
    <form class="flex flex-wrap items-end gap-3" onsubmit={send}>
      <div class="min-w-0 flex-1">
        <p class="text-surface-50 text-sm font-semibold flex items-center gap-2"><KeyRound size={14} /> Steam Guard</p>
        <p class="hint">{prompt.message}</p>
      </div>
      <input bind:value={code} maxlength="8" placeholder={prompt.code_kind === 'email' ? 'email code' : 'app code'}
             class="input w-32 font-mono uppercase" autocomplete="one-time-code" disabled={disabled || sending} />
      <button type="submit" class="btn btn-primary" disabled={disabled || sending || !code.trim()}>Send</button>
    </form>
  {:else}
    <p class="text-surface-50 text-sm font-semibold flex items-center gap-2"><Smartphone size={14} /> {prompt.message}</p>
  {/if}
</div>
