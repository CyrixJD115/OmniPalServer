<script lang="ts">
  import { ArrowDown, Pause, Play, Search } from '@lucide/svelte';

  let { content, label, maxHeight, searchable = false, caption = '' }: {
    content: string;
    label: string;
    maxHeight: string;
    searchable?: boolean;
    caption?: string;
  } = $props();

  let pane = $state<HTMLElement>();
  let query = $state('');
  // The server returns a sliding window. Preserve the actual text (and the
  // source it came from) while reading, even across truncation or rotation.
  let snapshot = $state.raw<{ content: string; caption: string } | null>(null);
  let paused = $state(false);
  const text = $derived(snapshot?.content ?? content);
  const changed = $derived(snapshot && (snapshot.content !== content || snapshot.caption !== caption));
  const visible = $derived.by(() => {
    const term = query.trim().toLowerCase();
    if (!term) return text;
    return text.split('\n').filter(line => line.toLowerCase().includes(term)).join('\n');
  });

  function freeze() {
    snapshot ??= { content, caption };
  }
  function resume() {
    paused = false;
    snapshot = null;
  }
  function scroll() {
    if (!pane || paused) return;
    if (pane.scrollHeight - pane.scrollTop - pane.clientHeight > 3) freeze();
    else resume();
  }
  $effect(() => {
    // Read the displayed string, so identical polling replies do no work.
    void visible;
    if (!snapshot && pane) pane.scrollTop = pane.scrollHeight;
  });
</script>

<div class="space-y-2">
  <div class="flex flex-wrap items-center gap-2 text-xs">
    {#if searchable}
      <label class="relative min-w-36 flex-1">
        <Search size={13} class="text-muted absolute top-1/2 left-2.5 -translate-y-1/2" />
        <input type="search" class="input pl-8 text-xs" bind:value={query} placeholder="Filter lines…" aria-label="Filter log lines" />
      </label>
    {/if}
    {#if snapshot}
      <button class="btn btn-neutral btn-sm gap-1.5" type="button" onclick={resume}>
        {#if paused}<Play size={13} />{:else}<ArrowDown size={13} />{/if}
        {changed ? 'New output · Jump to latest' : 'Resume follow'}
      </button>
    {:else}
      <button class="btn btn-ghost btn-sm gap-1.5" type="button" onclick={() => { paused = true; freeze(); }}>
        <Pause size={13} /> Pause follow
      </button>
    {/if}
  </div>
  {#if caption}<p class="text-muted break-all font-mono text-xs">{snapshot?.caption ?? caption}</p>{/if}
  <!-- Keyboard users need to be able to scroll the log independently. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre bind:this={pane} class="code-pane {maxHeight} overscroll-contain" aria-label={label}
       role="region" tabindex="0" onscroll={scroll}>{visible || (query ? 'No matching lines' : '…empty')}</pre>
</div>
