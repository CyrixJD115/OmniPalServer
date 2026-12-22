<script lang="ts">
  /**
   * Moderation through PalDefender. Punishments land in the mod's own
   * `Banlist.json`, which its anti-cheat also enforces — unlike a ban
   * through the game REST API, which the game never lists back. Messaging
   * has its own page.
   */
  import { pd } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { Gavel, ShieldOff, Globe, RefreshCw, Ban } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';

  const canKick = $derived($activePermissions.includes('PLAYERS_KICK'));
  const canBan = $derived($activePermissions.includes('PLAYERS_BAN'));
  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
  const idle = $derived(!$isServerRunning || !$overview?.rest.enabled);

  import IdPicker from './IdPicker.svelte';
  let target = $state('');
  let reason = $state('');
  let banIp = $state(false);
  let ip = $state('');
  let ipReason = $state('');
  let ipUser = $state('');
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

  function needs(p: string) {
    return `You need ${p} on this instance to do that.`;
  }
</script>


<div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
  <div class="card space-y-4">
    <h2 class="card-header flex items-center gap-2"><Gavel size={14} class="text-error-300" /> Punish a player</h2>
    <p class="hint">Target a player by UserId (<code>steam_…</code>, <code>gdk_…</code>) or PlayerUID — find both on the <a href="/paldefender/players" class="text-primary-400 hover:underline">Players</a> page.</p>
    <Field group label="Player">
      <IdPicker label="Player" kind="player" bind:value={target} disabled={!!busy} />
    </Field>
    <Field label="Reason" optional hint="Kept in PalDefender's ban list.">
      <input type="text" bind:value={reason} maxlength="200" class="input" />
    </Field>
    <label class="text-surface-200 flex cursor-pointer items-center gap-2 text-sm" title="Also ban the player's IP address">
      <input type="checkbox" bind:checked={banIp} /> Ban their IP too
    </label>
    <div class="flex flex-wrap gap-2">
      {#if canKick}
        <button type="button" onclick={kick} disabled={!!busy || !target.trim() || !!idle} class="btn btn-neutral"><Ban size={13} /> Kick</button>
      {:else}<span class="hint">{needs('PLAYERS_KICK')}</span>{/if}
      {#if canBan}
        <button type="button" onclick={ban} disabled={!!busy || !target.trim() || !!idle} class="btn btn-danger">Ban</button>
      {:else}<span class="hint">{needs('PLAYERS_BAN')}</span>{/if}
    </div>
  </div>

  <div class="card space-y-4">
    <h2 class="card-header flex items-center gap-2"><Globe size={14} class="text-error-300" /> Ban an IP address</h2>
    <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
      <Field label="IP address">
        <input type="text" bind:value={ip} placeholder="203.0.113.7" class="input font-mono" spellcheck="false" />
      </Field>
      <Field group label="Player" optional hint="Recorded next to the address.">
        <IdPicker label="Player to record" kind="player" bind:value={ipUser} disabled={!!busy} />
      </Field>
    </div>
    <Field label="Reason" optional>
      <input type="text" bind:value={ipReason} maxlength="200" class="input" />
    </Field>
    {#if canBan}
      <button type="button" onclick={banIpNow} disabled={!!busy || !ip.trim() || !!idle} class="btn btn-danger">Ban IP</button>
    {:else}
      <p class="hint">{needs('PLAYERS_BAN')}</p>
    {/if}
  </div>
</div>



<div class="card">
  <div class="mb-3 flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="card-header mb-1! flex items-center gap-2"><ShieldOff size={14} class="text-error-300" /> Ban list</h2>
      <p class="hint">PalDefender/Banlist.json — enforced by the mod's anti-cheat as well as at login. Only active bans are listed.</p>
    </div>
    <button type="button" onclick={loadBanlist} class="btn btn-ghost btn-icon" title="Refresh"><RefreshCw size={13} /></button>
  </div>
  {#if !banlistExists}
    <p class="text-muted py-6 text-center text-sm">No ban list yet — PalDefender writes it on its first ban, or once the server has run with the mod.</p>
  {:else if users.length === 0 && ips.length === 0}
    <p class="text-muted py-6 text-center text-sm">No bans on record.</p>
  {:else}
    <div class="overflow-x-auto">
      <table class="data-table">
        <thead>
          <tr><th>Who</th><th>State</th><th>By</th><th>Reason</th><th class="text-right"></th></tr>
        </thead>
        <tbody>
          {#each users.filter((e) => e.Active !== false) as e, i (i)}
            <tr>
              <td class="text-surface-50 font-mono">{e.UserId ?? '—'}</td>
              <td class="text-error-300">banned</td>
              <td class="text-surface-200">{e.BannedBy?.NameValue ?? e.BannedBy?.Type ?? '—'}</td>
              <td class="text-surface-200">{e.BannedBy?.Reason ?? '—'}</td>
              <td class="text-right">{#if canBan}<button type="button" class="btn btn-ghost btn-sm text-success-300" disabled={!!busy || idle || !e.UserId} onclick={() => (confirmUnban = { kind: 'user', id: e.UserId ?? '' })}>Unban</button>{/if}</td>
            </tr>
          {/each}
          {#each ips.filter((e) => e.Active !== false) as e, i (i)}
            <tr>
              <td class="text-surface-50 font-mono">{e.IP ?? '—'}</td>
              <td class="text-error-300">IP banned</td>
              <td class="text-surface-200">{e.BannedBy?.NameValue ?? e.BannedBy?.Type ?? '—'}</td>
              <td class="text-surface-200">{e.BannedBy?.Reason ?? '—'}</td>
              <td class="text-right">{#if canBan}<button type="button" class="btn btn-ghost btn-sm text-success-300" disabled={!!busy || idle || !e.IP} onclick={() => (confirmUnban = { kind: 'ip', id: e.IP ?? '' })}>Unban</button>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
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
