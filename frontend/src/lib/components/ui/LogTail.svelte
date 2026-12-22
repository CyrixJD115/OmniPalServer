<script lang="ts">
  /**
   * A polled tail of a log file in the server's folder: pick the source
   * (a fixed file, or the newest file of a folder), follow it while it
   * grows, and jump back to the end after reading further up. The Console
   * page's UE4SS / PalDefender views and PalDefender's own Logs tab share it.
   */
  import LogPane from './LogPane.svelte';
  import { api } from '$lib/api/client';
  import { RefreshCw } from '@lucide/svelte';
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

  let latest = $state.raw<{ content: string; size: number; truncated: boolean; path: string } | null>(null);
  let error = $state('');
  let refresh = () => {};
  let loading = $state(false);
  const source = $derived(sources.find((s) => s.id === value) ?? sources[0]);
  const target = $derived(source?.path ?? source?.latestDir);
  const fixed = $derived(source?.path !== undefined);
  const caption = $derived(latest
    ? latest.path + (latest.truncated ? ` · last ${Math.round(limit / 1024)} KiB of ${Math.round(latest.size / 1024)} KiB` : '')
    : '');

  $effect(() => {
    // Only primitive source attributes belong here. A refreshed overview can
    // create a new sources array without changing the log being read.
    const id = instanceId, path = target, file = fixed, bytes = limit;
    latest = null;
    error = '';
    if (!id || path === undefined) return;
    let cancelled = false;
    let fetching = false;
    async function poll() {
      if (cancelled || fetching || document.hidden) return;
      fetching = loading = true;
      try {
        const response = file
          ? await api.tailExplorer(id, path!, bytes)
          : await api.tailExplorerLatest(id, path!, bytes);
        if (cancelled) return;
        latest = response;
        error = '';
      } catch (e: any) {
        if (cancelled) return;
        const msg = String(e.message);
        error = msg.includes('404') ? (source.missing ?? msg) : msg;
      } finally {
        fetching = false;
        if (!cancelled) loading = false;
      }
    }
    refresh = poll;
    void poll();
    const timer = setInterval(poll, every);
    document.addEventListener('visibilitychange', poll);
    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', poll);
      clearInterval(timer);
    };
  });
</script>

<div class="card">
  <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      {#if sources.length > 1}
        <div class="pill-group" role="tablist" aria-label="Log source">
          {#each sources as s (s.id)}
            <button type="button" role="tab" aria-selected={source.id === s.id} onclick={() => (value = s.id)}>{s.label}</button>
          {/each}
        </div>
      {:else}
        <h2 class="card-header mb-0!">{source?.label}</h2>
      {/if}
      {#if source?.note}<span class="text-muted text-xs">{source.note}</span>{/if}
    </div>
    <div class="text-muted flex items-center gap-2 text-xs">
      <span class="flex items-center gap-1.5"><span class="status-dot running"></span> every {Math.round(every / 1000)}s</span>
      <button type="button" class="btn btn-ghost btn-icon" title="Refresh now" aria-label="Refresh log" disabled={loading} onclick={() => refresh()}>
        <RefreshCw size={13} />
      </button>
    </div>
  </div>

  {#if error}
    <p class="text-warning-300 py-2 text-xs" role="status">{error} {latest ? 'Showing the last successful refresh.' : ''}</p>
  {/if}
  {#if latest}
    {#key target}
      <LogPane content={latest.content} label={source.label} {caption} {maxHeight} searchable />
    {/key}
  {:else if !error}
    <p class="hint">Looking for the latest log…</p>
  {/if}
</div>
