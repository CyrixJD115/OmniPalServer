<script lang="ts">
  /**
   * A polled tail of a log file in the server's folder: pick the source
   * (a fixed file, or the newest file of a folder), follow it while it
   * grows, and jump back to the end after reading further up. The Console
   * page's UE4SS / PalDefender views and PalDefender's own Logs tab share it.
   */
  import { api } from '$lib/api/client';
  import { Info, RefreshCw } from '@lucide/svelte';
  import type { LogSource } from './types';


  let {
    instanceId,
    sources,
    value = $bindable(sources[0]?.id ?? ''),
    limit = 48 * 1024,
    every = 2000,
    maxHeight = 'max-h-[55vh]',
  }: {
    instanceId: string;
    sources: LogSource[];
    value?: string;
    limit?: number;
    every?: number;
    maxHeight?: string;
  } = $props();

  let content = $state('');
  let meta = $state<{ size: number; truncated: boolean; path: string } | null>(null);
  let error = $state('');
  let pane = $state<HTMLElement | null>(null);
  let epoch = 0;

  const source = $derived(sources.find((s) => s.id === value) ?? sources[0]);

  async function pollOnce() {
    if (!instanceId || !source || document.hidden) return;
    const mine = ++epoch;
    try {
      const res = source.path !== undefined
        ? await api.tailExplorer(instanceId, source.path, limit)
        : await api.tailExplorerLatest(instanceId, source.latestDir ?? '', limit);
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
      error = msg.includes('404') || msg.includes('No log files') ? (source.missing ?? msg) : msg;
      content = '';
      meta = null;
    }
  }

  // Poll only while mounted; switching source or instance resets the view.
  $effect(() => {
    instanceId;
    value;
    content = '';
    meta = null;
    error = '';
    void pollOnce();
    const timer = setInterval(() => void pollOnce(), every);
    return () => clearInterval(timer);
  });
</script>

<div class="card">
  <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      {#if sources.length > 1}
        <div class="pill-group" role="tablist" aria-label="Log source">
          {#each sources as s (s.id)}
            <button type="button" role="tab" aria-selected={value === s.id} onclick={() => (value = s.id)}>{s.label}</button>
          {/each}
        </div>
      {:else}
        <h2 class="card-header mb-0!">{source?.label}</h2>
      {/if}
      {#if source?.note}<span class="text-muted text-xs">{source.note}</span>{/if}
    </div>
    <div class="text-muted flex items-center gap-2 text-xs">
      <span class="flex items-center gap-1.5"><span class="status-dot running"></span> every {Math.round(every / 1000)}s</span>
      <button type="button" class="btn btn-ghost btn-icon" title="Refresh now" onclick={() => void pollOnce()}>
        <RefreshCw size={13} />
      </button>
    </div>
  </div>

  {#if error}
    <div class="text-muted px-4 py-8 text-center text-xs">{error}</div>
  {:else}
    <p class="text-muted mb-1.5 flex items-center gap-1.5 truncate text-xs" title={meta?.path}>
      <Info size={12} class="shrink-0" />
      <span class="truncate font-mono">{meta?.path ?? 'looking for the newest log…'}</span>
      {#if meta?.truncated}
        <span class="shrink-0">· showing the last {Math.round(limit / 1024)} KiB of {Math.round(meta.size / 1024)} KiB</span>
      {/if}
    </p>
    <div bind:this={pane} class="code-pane {maxHeight}" aria-live="off">{content || '…empty'}</div>
  {/if}
</div>
