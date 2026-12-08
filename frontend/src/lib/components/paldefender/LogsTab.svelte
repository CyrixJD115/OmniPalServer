<script lang="ts">
  /**
   * PalDefender's own logs: its main log, and the REST API log on builds
   * that write one — the file that explains why a REST call did or did not
   * work. A polled tail of the newest file in the chosen folder.
   */
  import { api } from '$lib/api/client';
  import { PD_LOG_DIRS } from '$lib/paldefender/api';
  import { activeInstanceId } from '$stores/instances';
  import { RotateCw, ScrollText } from '@lucide/svelte';

  let { restapiExists = false }: { restapiExists?: boolean } = $props();

  let source = $state<'main' | 'restapi'>('main');
  let content = $state('');
  let meta = $state<{ size: number; truncated: boolean; path: string } | null>(null);
  let error = $state('');
  let pane = $state<HTMLElement | null>(null);
  let poll: ReturnType<typeof setInterval> | undefined;
  let epoch = 0;

  const instanceId = $derived($activeInstanceId);

  async function pollOnce() {
    if (!instanceId || document.hidden) return;
    const mine = ++epoch;
    try {
      const res = await api.tailExplorerLatest(instanceId, PD_LOG_DIRS[source], 48 * 1024);
      if (mine !== epoch) return;
      error = '';
      meta = { size: res.size, truncated: res.truncated, path: res.path };
      // Auto-scroll only while the pane already sits at the bottom.
      const stick = !pane || pane.scrollTop + pane.clientHeight >= pane.scrollHeight - 24;
      content = res.content;
      if (stick) requestAnimationFrame(() => { if (pane) pane.scrollTop = pane.scrollHeight; });
    } catch (e: any) {
      if (mine !== epoch) return;
      const msg: string = e.message ?? '';
      error = msg.includes('404') || msg.includes('No log files')
        ? (source === 'restapi'
            ? 'No REST API log on this build yet — PalDefender writes its REST output into the main log unless Logs/RESTAPI exists.'
            : 'No PalDefender log yet — it appears once the server has started with the mod.')
        : msg;
      content = '';
      meta = null;
    }
  }

  // Poll only while the tab is mounted; switching source or instance resets.
  $effect(() => {
    instanceId;
    source;
    content = '';
    meta = null;
    error = '';
    void pollOnce();
    poll = setInterval(pollOnce, 2000);
    return () => { if (poll) clearInterval(poll); };
  });

  const sources = $derived([
    { id: 'main' as const, label: 'PalDefender log', dir: PD_LOG_DIRS.main },
    ...(restapiExists ? [{ id: 'restapi' as const, label: 'REST API log', dir: PD_LOG_DIRS.restapi }] : []),
  ]);
</script>

<div class="card">
  <div class="flex flex-wrap items-center justify-between gap-2 mb-2">
    <h2 class="card-header !mb-0 flex items-center gap-2"><ScrollText size={13} class="text-teal-400" /> PalDefender logs</h2>
    <div class="flex items-center gap-2 text-[10px] text-deep-400">
      <span class="flex items-center gap-1"><span class="status-dot running"></span> polls every 2s</span>
      <button class="btn-ghost p-1" title="Refresh now" onclick={() => void pollOnce()}><RotateCw size={12} /></button>
    </div>
  </div>

  <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px mb-2" role="tablist" aria-label="Log source">
    {#each sources as s (s.id)}
      <button role="tab" aria-selected={source === s.id} onclick={() => (source = s.id)}
              class="text-xs px-3 py-1.5 uppercase tracking-wider font-semibold transition-colors
                     {source === s.id ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
        {s.label}
      </button>
    {/each}
  </div>

  {#if !restapiExists}
    <p class="text-[10px] text-deep-400 mb-2">
      This build has no <code class="font-mono">Logs/RESTAPI</code> folder; REST API lines are in the main log. Look for
      <code class="font-mono">[RESTAPI] Running PalDefender RESTAPI on port …</code> to confirm it started.
    </p>
  {/if}

  {#if error}
    <div class="py-8 text-center text-xs text-deep-400 px-4">{error}</div>
  {:else}
    <p class="text-[10px] text-deep-400 mb-1 truncate" title={meta?.path}>
      {meta?.path ?? 'newest log in the folder'}
      {#if meta?.truncated}<span class="ml-2">showing the last {Math.round(48 * 1024 / 1024)} KiB of {Math.round(meta.size / 1024)} KiB</span>{/if}
    </p>
    <div bind:this={pane} class="border-2 border-deep-600/40 bg-black/40 font-mono text-[11px] leading-5 overflow-auto max-h-[55vh] p-3 whitespace-pre-wrap break-all text-deep-200">{content || '…empty'}</div>
  {/if}
</div>
