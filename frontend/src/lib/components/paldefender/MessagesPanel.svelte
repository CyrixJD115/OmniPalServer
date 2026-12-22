<script lang="ts">
  /**
   * Messaging through PalDefender: a broadcast to everyone, an alert shown
   * prominently on screen, and direct messages to one or more players. All
   * three go over the mod's REST API, so they need it enabled and a running
   * server.
   */
  import { PD_SEND_TYPES, pd } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { Megaphone, AlertTriangle, MessageSquare } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';
  import Callout from '$components/ui/Callout.svelte';

  const canSend = $derived($activePermissions.includes('CONSOLE_SEND'));
  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
  const idle = $derived(!$isServerRunning || !$overview?.rest.enabled);
  const needs = 'You need CONSOLE_SEND on this instance to send messages.';

  let broadcast = $state('');
  let alert = $state('');
  let sendType = $state('PlayerChat');
  let targets = $state('');
  const recipients = $derived([...new Set(targets.split(/[\n,]/).map(t => t.trim()).filter(Boolean))]);
  let message = $state('');
  let busy = $state('');

  async function act(what: string, run: () => Promise<unknown>, ok: string, after?: () => void) {
    busy = what;
    try {
      await run();
      addToast(ok, 'success');
      after?.();
    } catch (e: any) {
      addToast(e.message, 'error', 8000);
    }
    busy = '';
  }

  const sendBroadcast = () =>
    act('broadcast', () => pd.call('POST', 'Broadcast', { Message: broadcast }), 'Broadcast sent', () => (broadcast = ''));
  const sendAlert = () =>
    act('alert', () => pd.call('POST', 'Alert', { Message: alert }), 'Alert sent', () => (alert = ''));
  /** One player, or several — the mod takes `UserID` or `UserIDs`, never both. */
  const sendDirect = () => {
    const list = recipients;
    if (!list.length) return;
    const body = list.length > 1 ? { SendType: sendType, Message: message, UserIDs: list } : { SendType: sendType, Message: message, UserID: list[0] };
    return act('direct', () => pd.call('POST', 'SendPlayerMessage', body), `Sent to ${list.length} player${list.length === 1 ? '' : 's'}`, () => (message = ''));
  };
</script>

{#if !canSend}
  <Callout tone="info">{needs}</Callout>
{/if}


<div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
  <div class="card space-y-4">
    <h2 class="card-header flex items-center gap-2"><Megaphone size={14} class="text-primary-300" /> Broadcast</h2>
    <Field label="Message" hint="Shown in chat to every player online.">
      <input type="text" bind:value={broadcast} maxlength="500" class="input" disabled={!canSend || !!busy} />
    </Field>
    <button type="button" onclick={sendBroadcast} disabled={!!busy || !broadcast.trim() || !canSend || !!idle} class="btn btn-primary">
      <Megaphone size={13} /> Broadcast
    </button>
  </div>

  <div class="card space-y-4">
    <h2 class="card-header flex items-center gap-2"><AlertTriangle size={14} class="text-warning-300" /> Alert</h2>
    <Field label="Message" hint="Shown prominently on every player's screen.">
      <textarea bind:value={alert} rows="2" maxlength="500" class="input" disabled={!canSend || !!busy}></textarea>
    </Field>
    <button type="button" onclick={sendAlert} disabled={!!busy || !alert.trim() || !canSend || !!idle} class="btn btn-warning">
      <AlertTriangle size={13} /> Send alert
    </button>
  </div>

  <div class="card space-y-4 lg:col-span-2">
    <h2 class="card-header flex items-center gap-2"><MessageSquare size={14} class="text-secondary-300" /> Direct message</h2>
    <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
      <Field label="Type" hint="Where the message lands: the player's chat, the global or guild channel, or their log.">
        <select bind:value={sendType} class="input w-full font-mono" disabled={!canSend || !!busy} aria-label="Message type">
          {#each PD_SEND_TYPES as t (t)}<option value={t}>{t}</option>{/each}
        </select>
      </Field>
      <Field label="Players" hint="UserIds, one per line or separated by commas. Find them on the Players page.">
        <textarea bind:value={targets} rows="2" class="input font-mono" spellcheck="false" disabled={!canSend || !!busy} placeholder="steam_…" aria-label="Recipients"></textarea>
      </Field>
    </div>
    <Field label="Message" group>
      <input type="text" bind:value={message} maxlength="500" class="input" disabled={!canSend || !!busy} aria-label="Message" />
    </Field>
    <button type="button" onclick={sendDirect} disabled={!!busy || !message.trim() || !recipients.length || !canSend || !!idle} class="btn btn-primary">
      <MessageSquare size={13} /> Send
    </button>
  </div>
</div>
