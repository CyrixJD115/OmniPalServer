<script lang="ts">
  /**
   * Start / Restart / Stop for the active instance — the one lifecycle bar
   * the Dashboard and the Console share. An action is only ACCEPTED by the
   * server; the reply names it and its state, and the status stream (or a
   * refetch) carries it until the new world is ready.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { serverStatus, isServerRunning, isServerUp, playersHint } from '$stores/index';
  import { activePermissions } from '$stores/instances';
  import { Play, RotateCw, Square } from '@lucide/svelte';

  let { small = false }: { small?: boolean } = $props();

  let acting = $state<string | null>(null);
  const can = $derived($activePermissions.includes('SERVER_MANAGE'));
  const size = $derived(small ? 'btn-sm' : '');

  async function act(action: 'start' | 'stop' | 'kill' | 'restart' | 'update') {
    acting = action;
    try {
      const res = await api.activeAction(action);
      // Say who this disconnects: a restart is only reported as accepted
      // here, and finishes when the new server's world is ready.
      const hint = playersHint(res.players_online);
      const disconnects = hint && (action === 'restart' || action === 'stop' || action === 'kill');
      addToast(disconnects ? `${res.message} — ${hint}.` : res.message, res.success ? 'success' : 'error', disconnects ? 7000 : 4000);
      if (res.success) {
        // Not every account gets the status stream; a refetch keeps the
        // buttons honest for them too.
        setTimeout(async () => {
          try {
            serverStatus.set(await api.getServerStatus());
          } catch { /* the stream or the next poll catches up */ }
        }, 1500);
      }
    } catch (e: any) {
      addToast(`Action failed: ${e.message}`, 'error');
    }
    acting = null;
  }
</script>

{#if can}
  <div class="flex flex-wrap gap-2">
    <button onclick={() => act('start')} disabled={$isServerUp || acting !== null} class="btn btn-success {size} gap-2">
      <Play size={14} /> {acting === 'start' ? 'Starting…' : 'Start'}
    </button>
    <!-- A restart needs a server whose world is up; Stop stays available
         while one is on its way so a stuck restart can still be cut. -->
    <button onclick={() => act('restart')} disabled={!$isServerRunning || acting !== null} class="btn btn-neutral {size} gap-2"
            title={$serverStatus.players_online ? playersHint($serverStatus.players_online) : 'Restart the server'}>
      <RotateCw size={14} class={$serverStatus.status === 'restarting' ? 'animate-spin' : ''} />
      {acting === 'restart' || $serverStatus.status === 'restarting' ? 'Restarting…' : 'Restart'}
    </button>
    <button onclick={() => act('stop')} disabled={!$isServerUp || acting !== null} class="btn btn-danger {size} gap-2"
            title={$serverStatus.players_online ? playersHint($serverStatus.players_online) : 'Stop the server'}>
      <Square size={14} /> {acting === 'stop' ? 'Stopping…' : 'Stop'}
    </button>
  </div>
{/if}
