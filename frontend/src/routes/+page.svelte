<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { serverStatus, metrics, isServerRunning, isServerUp, playersHint } from '$stores/index';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { Play, Square, RotateCw, Terminal, Users, HardDrive, Globe, Cpu, Clock, Activity, Puzzle } from '@lucide/svelte';
    import AtAGlance from '$lib/components/dashboard/AtAGlance.svelte';

  let loading = $state(true);
  let acting = $state<string | null>(null);

  function formatUptime(seconds: number): string {
    const h = Math.floor(seconds / 3600);
    const m = Math.floor((seconds % 3600) / 60);
    const s = Math.floor(seconds % 60);
    return `${h.toString().padStart(2, '0')}:${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
  }

  onMount(async () => {
    try {
      const s = await api.getServerStatus();
      serverStatus.set(s);
    } catch {
      addToast('Could not reach backend', 'error');
    }
    loading = false;
  });

  async function act(action: string) {
    acting = action;
    try {
      const res = await api.activeAction(action as 'start' | 'stop' | 'kill' | 'restart' | 'update');
      // Say who this disconnects: a restart is only reported as accepted
      // here, and finishes when the new server's world is ready.
      const hint = playersHint(res.players_online);
      const disconnects = hint && (action === 'restart' || action === 'stop' || action === 'kill');
      addToast(disconnects ? `${res.message} — ${hint}.` : res.message, res.success ? 'success' : 'error', disconnects ? 7000 : 4000);
      if (res.success) {
        setTimeout(async () => {
          try {
            const s = await api.getServerStatus();
            serverStatus.set(s);
          } catch { /* ignore */ }
        }, 1500);
      }
    } catch (e: any) {
      addToast(`Action failed: ${e.message}`, 'error');
    }
    acting = null;
  }
</script>

<div class="space-y-6">
  <!-- Header -->
  <div class="flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest flex items-center gap-3">
        <!-- The Omnipal gem (assets/OmniPal_Network_Gem.png): the dashboard emblem. -->
        <img src="/gem.png" alt="" width={40} height={40}
             class="brand-gem w-10 h-10 object-contain" />
        Dashboard
      </h1>
      <div class="accent-divider mt-2 w-48"></div>
    </div>
    {#if $activeInstance && $activePermissions.includes('SERVER_MANAGE')}
      <div class="flex gap-2">
        <button onclick={() => act('start')} disabled={$isServerUp || acting !== null}
                class="btn-success flex items-center gap-2 text-xs">
          <Play size={14} /> {acting === 'start' ? 'Starting...' : 'Start'}
        </button>
        <!-- A restart needs a server whose world is up; Stop stays available
             while one is on its way so a stuck restart can still be cut. -->
        <button onclick={() => act('restart')} disabled={!$isServerRunning || acting !== null}
                title={$serverStatus.players_online ? playersHint($serverStatus.players_online) : 'Restart the server'}
                class="btn-secondary flex items-center gap-2 text-xs">
          <RotateCw size={14} class={$serverStatus.status === 'restarting' ? 'animate-spin' : ''} />
          {acting === 'restart' || $serverStatus.status === 'restarting' ? 'Restarting...' : 'Restart'}
        </button>
        <button onclick={() => act('stop')} disabled={!$isServerUp || acting !== null}
                title={$serverStatus.players_online ? playersHint($serverStatus.players_online) : 'Stop the server'}
                class="btn-danger flex items-center gap-2 text-xs">
          <Square size={14} /> {acting === 'stop' ? 'Stopping...' : 'Stop'}
        </button>
      </div>
    {/if}
  </div>

  {#if !$activeInstance}
    <div class="card text-center py-12 text-deep-400 text-xs">
      <Puzzle size={26} class="mx-auto mb-3 opacity-50" />
      <p class="text-sm text-strong font-semibold mb-1">No instances yet</p>
      <p>
        This panel manages one or more Palworld servers you create.
        <a href="/instances" class="text-pal-400 hover:text-pal-300 underline">Create your first instance</a> to get started.
      </p>
    </div>
  {:else}
  <!-- Status Cards -->
  <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-4">
    <div class="card">
      <div class="flex items-center justify-between mb-3">
        <span class="text-deep-400 text-xs uppercase tracking-wider">Status</span>
        <span class="status-dot {$serverStatus.status}"></span>
      </div>
      <p class="text-xl font-bold {$isServerRunning ? 'text-teal-400' : $isServerUp ? 'text-yellow-300' : 'text-red-400'} uppercase tracking-wider">
        {$serverStatus.status}
      </p>
      {#if $serverStatus.action?.state === 'running'}
        <p class="text-yellow-300 text-xs mt-1" title={$serverStatus.action.id}>
          {$serverStatus.action.kind} in progress — until the new world is ready
        </p>
      {:else if $serverStatus.action?.state === 'failed' && $serverStatus.action.message}
        <p class="text-red-300 text-xs mt-1">{$serverStatus.action.message}</p>
      {:else if $serverStatus.action?.state === 'done' && $serverStatus.action.message}
        <p class="text-teal-300 text-xs mt-1">{$serverStatus.action.message}</p>
      {/if}
      {#if $serverStatus.pid}
        <p class="text-deep-400 text-xs mt-1 font-mono">PID {$serverStatus.pid}</p>
      {/if}
    </div>

    <div class="card">
      <div class="flex items-center justify-between mb-3">
        <span class="text-deep-400 text-xs uppercase tracking-wider">Uptime</span>
        <Clock size={16} class="text-pal-400" />
      </div>
      <p class="text-xl font-bold text-strong font-mono">
        {$serverStatus.uptime > 0 ? formatUptime($serverStatus.uptime) : '--:--:--'}
      </p>
    </div>

    <div class="card">
      <div class="flex items-center justify-between mb-3">
        <span class="text-deep-400 text-xs uppercase tracking-wider">CPU</span>
        <Cpu size={16} class="text-teal-400" />
      </div>
      <p class="text-xl font-bold text-strong font-mono">{$metrics?.cpu_percent?.toFixed(1) ?? '--'}</p>
      <div class="mt-2 h-2 pal-slot overflow-hidden">
        <div class="h-full bg-teal-500 transition-all duration-500" style="width: {Math.min($metrics?.cpu_percent ?? 0, 100)}%"></div>
      </div>
    </div>

    <div class="card">
      <div class="flex items-center justify-between mb-3">
        <span class="text-deep-400 text-xs uppercase tracking-wider">Memory</span>
        <Activity size={16} class="text-pal-400" />
      </div>
      <p class="text-xl font-bold text-strong font-mono">{$metrics?.memory_mb ? $metrics.memory_mb.toFixed(0) + ' MB' : '--'}</p>
      <div class="mt-2 h-2 pal-slot overflow-hidden">
        <div class="h-full bg-pal-500 transition-all duration-500" style="width: {Math.min($metrics?.memory_percent ?? 0, 100)}%"></div>
      </div>
    </div>
  </div>

  <AtAGlance instanceId={$activeInstance.id} />
  {/if}

  <!-- Quick Actions -->
  <div class="card">
    <h2 class="card-header">Quick Actions</h2>
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
      <a href="/console" class="flex items-center gap-3 p-3 border border-deep-600/30 hover:border-pal-500/30 bg-deep-900/50 hover:bg-deep-800 transition-all">
        <Terminal size={18} class="text-pal-400" />
        <span class="text-xs uppercase tracking-wider font-semibold">Console</span>
      </a>
      <a href="/backups" class="flex items-center gap-3 p-3 border border-deep-600/30 hover:border-pal-500/30 bg-deep-900/50 hover:bg-deep-800 transition-all">
        <HardDrive size={18} class="text-teal-400" />
        <span class="text-xs uppercase tracking-wider font-semibold">Backups</span>
      </a>
      <a href="/players" class="flex items-center gap-3 p-3 border border-deep-600/30 hover:border-pal-500/30 bg-deep-900/50 hover:bg-deep-800 transition-all">
        <Users size={18} class="text-pal-400" />
        <span class="text-xs uppercase tracking-wider font-semibold">Players</span>
      </a>
      <a href="/saves" class="flex items-center gap-3 p-3 border border-deep-600/30 hover:border-pal-500/30 bg-deep-900/50 hover:bg-deep-800 transition-all">
        <Globe size={18} class="text-teal-400" />
        <span class="text-xs uppercase tracking-wider font-semibold">Saves</span>
      </a>
    </div>
  </div>
</div>


