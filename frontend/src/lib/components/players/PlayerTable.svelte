<script lang="ts">
  /** Player history table with per-row moderation actions. */
  import type { PlayerRecord } from '$types/index';
  import { ago, dateTime, duration } from '$lib/players/format';
  import { Ban, Copy, ListPlus, ListX, LogOut, Trash2, Zap } from '@lucide/svelte';
  import { addToast } from '$stores/toast';

  type PlayerAction = 'kick' | 'ban' | 'unban' | 'whitelist_add' | 'whitelist_remove' | 'forget';

  let { players, onlineKeys, can, onaction, ontogglewhitelist }: {
    players: PlayerRecord[];
    onlineKeys: Set<string>;
    can: { kick: boolean; ban: boolean };
    onaction: (action: PlayerAction, p: PlayerRecord) => void;
    ontogglewhitelist: (p: PlayerRecord) => void;
  } = $props();

  let now = $state(Date.now() / 1000);
  $effect(() => {
    const t = setInterval(() => (now = Date.now() / 1000), 30_000);
    return () => clearInterval(t);
  });

  async function copy(text: string) {
    try { await navigator.clipboard.writeText(text); addToast('Copied', 'success'); } catch { /* ignore */ }
  }
</script>

<div class="overflow-x-auto">
  <table class="w-full text-xs">
    <thead>
      <tr class="text-deep-400 border-b border-deep-600/30 uppercase tracking-wider text-[10px]">
        <th class="text-left py-2 px-3 font-medium">Player</th>
        <th class="text-left py-2 px-3 font-medium">Status</th>
        <th class="text-right py-2 px-3 font-medium hidden md:table-cell">Sessions</th>
        <th class="text-right py-2 px-3 font-medium hidden md:table-cell">Playtime</th>
        <th class="text-left py-2 px-3 font-medium hidden lg:table-cell">Last seen</th>
        <th class="text-right py-2 px-3 font-medium">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each players as p (p.key)}
        {@const online = onlineKeys.has(p.user_id ?? `name:${p.name.toLowerCase()}`) || p.online_since !== null}
        <tr class="border-b border-deep-700/20 hover:bg-deep-800/30">
          <td class="py-2 px-3">
            <div class="flex items-center gap-2.5">
              <span class="w-7 h-7 shrink-0 flex items-center justify-center font-bold text-[11px] uppercase
                           {online ? 'bg-teal-500/20 text-teal-300' : 'bg-deep-700/50 text-deep-300'}">{p.name.slice(0, 2)}</span>
              <div class="min-w-0">
                <p class="text-strong font-medium truncate flex items-center gap-1.5">
                  {p.name}
                  {#if p.level}<span class="text-[10px] text-deep-400 font-mono">lvl {p.level}</span>{/if}
                </p>
                <p class="font-mono text-[10px] text-deep-400 truncate max-w-[18rem]" title={p.user_id ?? ''}>{p.user_id ?? p.key}</p>
              </div>
              <button class="btn-ghost p-1 opacity-50 hover:opacity-100" title="Copy userId"
                      onclick={() => p.user_id && copy(p.user_id)}>
                <Copy size={11} />
              </button>
            </div>
          </td>
          <td class="py-2 px-3">
            {#if online}
              <span class="badge-running">online</span>
            {:else}
              <span class="badge-stopped">offline</span>
            {/if}
            {#if p.whitelisted}<span class="badge-info ml-1" title="On the panel whitelist">wl</span>{/if}
            {#if p.banned}<span class="badge-stopped ml-1" title="In the ban ledger">banned</span>{/if}
          </td>
          <td class="py-2 px-3 text-right font-mono hidden md:table-cell">{p.sessions}</td>
          <td class="py-2 px-3 text-right font-mono hidden md:table-cell">{duration(p.playtime_secs)}</td>
          <td class="py-2 px-3 hidden lg:table-cell" title={dateTime(p.last_seen)}>
            <span class="text-deep-300">{ago(p.last_seen, now)}</span>
            {#if p.last_ip}<span class="block text-[10px] text-deep-500 font-mono">{p.last_ip}</span>{/if}
          </td>
          <td class="py-2 px-3">
            <div class="flex justify-end gap-1">
              {#if online && can.kick}
                <button class="btn-ghost p-1.5 text-yellow-300" title="Kick" onclick={() => onaction('kick', p)}><LogOut size={13} /></button>
              {/if}
              {#if can.ban}
                {#if p.banned}
                  <button class="btn-ghost p-1.5 text-teal-300" title="Unban" onclick={() => onaction('unban', p)}><Zap size={13} /></button>
                {:else}
                  <button class="btn-ghost p-1.5 text-red-300" title="Ban" onclick={() => onaction('ban', p)}><Ban size={13} /></button>
                {/if}
              {/if}
              {#if can.ban}
                {#if p.whitelisted}
                  <button class="btn-ghost p-1.5 text-deep-300" title="Remove from whitelist" onclick={() => ontogglewhitelist(p)}><ListX size={13} /></button>
                {:else}
                  <button class="btn-ghost p-1.5 text-teal-300" title="Add to whitelist" onclick={() => ontogglewhitelist(p)}><ListPlus size={13} /></button>
                {/if}
              {/if}
              {#if can.ban}
                <button class="btn-ghost p-1.5 text-deep-400" title="Forget history" onclick={() => onaction('forget', p)}><Trash2 size={13} /></button>
              {/if}
            </div>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
