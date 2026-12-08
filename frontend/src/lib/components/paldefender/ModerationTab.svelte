<script lang="ts">
  /**
   * Moderation and messaging through PalDefender. Punishments land in the
   * mod's own `Banlist.json`, which its anti-cheat also enforces — unlike a
   * ban through the game REST API, which the game never lists back.
   */
  import { PD_SEND_TYPES, pd } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { Gavel, Megaphone, ShieldOff } from '@lucide/svelte';

  const canKick = $derived($activePermissions.includes('PLAYERS_KICK'));
  const canBan = $derived($activePermissions.includes('PLAYERS_BAN'));
  const canSend = $derived($activePermissions.includes('CONSOLE_SEND'));
  const idle = $derived(!$isServerRunning ? 'The server is not running.' : '');

  let target = $state('');
  let reason = $state('');
  let banIp = $state(false);
  let ip = $state('');
  let ipReason = $state('');
  let ipUser = $state('');
  let broadcast = $state('');
  let alert = $state('');
  let sendType = $state('PlayerChat');
  let targets = $state('');
  let message = $state('');
  let busy = $state('');
  let confirmUnban = $state<{ kind: 'user' | 'ip'; id: string } | null>(null);

  // The mod's ban records straight from Banlist.json.
  let banlist = $state<Record<string, unknown> | null>(null);
  let banlistExists = $state(false);

  type Entry = { UserId?: string; IP?: string; Active?: boolean; BannedBy?: { NameValue?: string; Type?: string; Reason?: string } };
  const users = $derived(Array.isArray(banlist?.UserEntries) ? (banlist!.UserEntries as Entry[]) : []);
  const ips = $derived(Array.isArray(banlist?.IPEntries) ? (banlist!.IPEntries as Entry[]) : []);

  async function loadBanlist() {
    try {
      const r = await pd.banlist();
      banlist = r.banlist;
      banlistExists = r.exists;
    } catch { banlist = null; }
  }
  $effect(() => { void loadBanlist(); });

  async function act(what: string, run: () => Promise<unknown>, ok: string) {
    busy = what;
    try {
      await run();
      addToast(ok, 'success');
      await loadBanlist();
    } catch (e: any) {
      addToast(e.message, 'error', 8000);
    }
    busy = '';
  }

  const id = () => encodeURIComponent(target.trim());
  const kick = () => target.trim() && act('kick', () => pd.call('POST', `kick/${id()}`, { Reason: reason }), `Kicked ${target.trim()}`);
  const ban = () => target.trim() && act('ban', () => pd.call('POST', `ban/${id()}`, { Reason: reason, IP: banIp }), `Banned ${target.trim()}`);
  const unban = (userId: string) => act('unban', () => pd.call('POST', `unban/${encodeURIComponent(userId)}`, { Reason: reason }), `Unbanned ${userId}`);
  const banIpNow = () => ip.trim() && act('banip', () => pd.call('POST', `banip/${encodeURIComponent(ip.trim())}`, { Reason: ipReason, UserId: ipUser.trim() || undefined }), `Banned IP ${ip.trim()}`);
  const unbanIp = (address: string) => act('unbanip', () => pd.call('POST', `unbanip/${encodeURIComponent(address)}`, { Reason: ipReason }), `Unbanned ${address}`);

  async function sendBroadcast() {
    await act('broadcast', () => pd.call('POST', 'Broadcast', { Message: broadcast }), 'Broadcast sent');
    broadcast = '';
  }
  async function sendAlert() {
    await act('alert', () => pd.call('POST', 'Alert', { Message: alert }), 'Alert sent');
    alert = '';
  }
  /** One player, or several — the mod takes `UserID` or `UserIDs`, never both. */
  async function sendDirect() {
    const list = targets.split(/[\n,]/).map((t) => t.trim()).filter(Boolean);
    const body = list.length > 1 ? { SendType: sendType, Message: message, UserIDs: list } : { SendType: sendType, Message: message, UserID: list[0] };
    await act('direct', () => pd.call('POST', 'SendPlayerMessage', body), `Sent to ${list.length} player${list.length === 1 ? '' : 's'}`);
    message = '';
  }

  function needs(p: string) {
    return `You need ${p} on this instance to do that.`;
  }
</script>

<div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
  <div class="card space-y-3">
    <h2 class="card-header flex items-center gap-2"><Gavel size={13} class="text-red-300" /> Punishments</h2>
    <p class="text-[11px] text-deep-400">Target a player by UserId (<code class="font-mono">steam_…</code>, <code class="font-mono">gdk_…</code>) or PlayerUID — find both on the Players tab.</p>
    <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Player</span>
      <input type="text" bind:value={target} placeholder="steam_7656…" class="input w-full text-xs py-1.5 font-mono" spellcheck="false" /></label>
    <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Reason (optional)</span>
      <input type="text" bind:value={reason} maxlength="200" class="input w-full text-xs py-1.5" /></label>
    <div class="flex flex-wrap gap-2">
      {#if canKick}
        <button onclick={kick} disabled={!!busy || !target.trim() || !!idle} class="btn-secondary text-xs py-1.5 px-3 disabled:opacity-40" title={idle || `Kick ${target}`}>Kick</button>
      {:else}<span class="text-[10px] text-deep-400 self-center">{needs('PLAYERS_KICK')}</span>{/if}
      {#if canBan}
        <button onclick={ban} disabled={!!busy || !target.trim() || !!idle} class="btn-danger text-xs py-1.5 px-3 disabled:opacity-40">Ban</button>
        <label class="flex items-center gap-1.5 text-[11px] text-deep-300 self-center cursor-pointer" title="Ban the player's IP address as well">
          <input type="checkbox" bind:checked={banIp} class="accent-pal-500" /> Ban IP too</label>
      {:else}<span class="text-[10px] text-deep-400 self-center">{needs('PLAYERS_BAN')}</span>{/if}
    </div>
    {#if idle}<p class="text-[11px] text-yellow-300">{idle} Punishments need the running server.</p>{/if}

    <div class="border-t border-deep-700/40 pt-3 space-y-2">
      <h3 class="text-xs font-semibold text-strong uppercase tracking-wider">IP ban</h3>
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
        <label class="block"><span class="block text-deep-400 mb-1">IP address</span>
          <input type="text" bind:value={ip} placeholder="203.0.113.7" class="input w-full text-xs py-1.5 font-mono" spellcheck="false" /></label>
        <label class="block"><span class="block text-deep-400 mb-1">Player (optional)</span>
          <input type="text" bind:value={ipUser} placeholder="steam_…" class="input w-full text-xs py-1.5 font-mono" spellcheck="false" /></label>
      </div>
      <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Reason (optional)</span>
        <input type="text" bind:value={ipReason} maxlength="200" class="input w-full text-xs py-1.5" /></label>
      {#if canBan}
        <button onclick={banIpNow} disabled={!!busy || !ip.trim() || !!idle} class="btn-danger text-xs py-1.5 px-3 disabled:opacity-40">Ban IP</button>
      {/if}
    </div>
  </div>

  <div class="space-y-4">
    <div class="card space-y-3">
      <h2 class="card-header flex items-center gap-2"><Megaphone size={13} class="text-pal-300" /> Messaging</h2>
      {#if !canSend}
        <p class="text-[11px] text-deep-400">{needs('CONSOLE_SEND')}</p>
      {/if}
      <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Broadcast to everyone</span>
        <input type="text" bind:value={broadcast} maxlength="500" class="input w-full text-xs py-1.5" disabled={!canSend} /></label>
      <button onclick={sendBroadcast} disabled={!!busy || !broadcast.trim() || !canSend || !!idle} class="btn-primary text-xs py-1.5 px-3 disabled:opacity-40">Broadcast</button>

      <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Alert (shown prominently on screen)</span>
        <textarea bind:value={alert} rows="2" maxlength="500" class="input w-full text-xs py-1.5" disabled={!canSend}></textarea></label>
      <button onclick={sendAlert} disabled={!!busy || !alert.trim() || !canSend || !!idle} class="btn-primary text-xs py-1.5 px-3 disabled:opacity-40">Send alert</button>
    </div>

    <div class="card space-y-3">
      <h2 class="card-header">Direct message</h2>
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs">
        <label class="block"><span class="block text-deep-400 mb-1">Type</span>
          <select bind:value={sendType} class="input w-full text-xs py-1.5 font-mono" disabled={!canSend}>
            {#each PD_SEND_TYPES as t (t)}<option value={t}>{t}</option>{/each}
          </select></label>
        <label class="block"><span class="block text-deep-400 mb-1">Player(s) — one per line</span>
          <textarea bind:value={targets} rows="2" class="input w-full text-xs py-1.5 font-mono" spellcheck="false" disabled={!canSend} placeholder="steam_…"></textarea></label>
      </div>
      <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Message</span>
        <input type="text" bind:value={message} maxlength="500" class="input w-full text-xs py-1.5" disabled={!canSend} /></label>
      <button onclick={sendDirect} disabled={!!busy || !message.trim() || !targets.trim() || !canSend || !!idle} class="btn-primary text-xs py-1.5 px-3 disabled:opacity-40">Send</button>
    </div>
  </div>
</div>

<div class="card">
  <div class="flex items-center justify-between mb-2">
    <h2 class="card-header !mb-0 flex items-center gap-2"><ShieldOff size={13} class="text-red-300" /> Ban list <span class="font-sans normal-case tracking-normal text-deep-400">PalDefender/Banlist.json</span></h2>
    <button onclick={loadBanlist} class="btn-ghost text-[10px] uppercase tracking-wider">Refresh</button>
  </div>
  {#if !banlistExists}
    <p class="text-xs text-deep-400">No ban list yet — PalDefender writes it on its first ban, or once the server has run with the mod.</p>
  {:else if users.length === 0 && ips.length === 0}
    <p class="text-xs text-deep-400">No bans on record.</p>
  {:else}
    <div class="overflow-x-auto">
      <table class="w-full text-[11px]">
        <thead><tr class="border-b border-deep-600/20 text-deep-400 uppercase tracking-wider text-[10px] text-left">
          <th class="px-2 py-1.5">Who</th><th class="px-2 py-1.5">State</th><th class="px-2 py-1.5">By</th><th class="px-2 py-1.5">Reason</th><th class="px-2 py-1.5"></th></tr></thead>
        <tbody>
          {#each users.filter((e) => e.Active !== false) as e, i (i)}
            <tr class="border-b border-deep-700/20">
              <td class="px-2 py-1.5 font-mono text-strong">{e.UserId ?? '—'}</td>
              <td class="px-2 py-1.5 text-red-300">banned</td>
              <td class="px-2 py-1.5 text-deep-300">{e.BannedBy?.NameValue ?? e.BannedBy?.Type ?? '—'}</td>
              <td class="px-2 py-1.5 text-deep-300">{e.BannedBy?.Reason ?? '—'}</td>
              <td class="px-2 py-1.5 text-right">{#if canBan}<button class="btn-ghost text-[10px] text-teal-300" onclick={() => (confirmUnban = { kind: 'user', id: e.UserId ?? '' })}>Unban</button>{/if}</td>
            </tr>
          {/each}
          {#each ips.filter((e) => e.Active !== false) as e, i (i)}
            <tr class="border-b border-deep-700/20">
              <td class="px-2 py-1.5 font-mono text-strong">{e.IP ?? '—'}</td>
              <td class="px-2 py-1.5 text-red-300">IP banned</td>
              <td class="px-2 py-1.5 text-deep-300">{e.BannedBy?.NameValue ?? e.BannedBy?.Type ?? '—'}</td>
              <td class="px-2 py-1.5 text-deep-300">{e.BannedBy?.Reason ?? '—'}</td>
              <td class="px-2 py-1.5 text-right">{#if canBan}<button class="btn-ghost text-[10px] text-teal-300" onclick={() => (confirmUnban = { kind: 'ip', id: e.IP ?? '' })}>Unban</button>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="mt-2 text-[10px] text-deep-400">Only active bans are listed. Unbanning goes through PalDefender, so its REST API must be enabled and the server running.</p>
  {/if}
</div>

<ConfirmDialog open={confirmUnban !== null} title="Lift this ban?" variant="primary" confirmText="Unban"
               message={confirmUnban ? `Unban ${confirmUnban.id}? They can join again right away.` : ''}
               onconfirm={() => {
                 if (!confirmUnban) return;
                 const c = confirmUnban;
                 confirmUnban = null;
                 if (c.kind === 'user') unban(c.id); else unbanIp(c.id);
               }}
               oncancel={() => (confirmUnban = null)} />
