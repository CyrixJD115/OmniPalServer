<!-- Shared terminal widget used by the Console and Broadcaster pages:
     ANSI rendering with sanitization, filter/regex/level search with match
     navigation, download, stick-scroll with jump-to-latest, freeze-while-
     scrolled-up, wrap + timestamp toggles, and a drag-resizable, viewport-
     adaptive height persisted per instance of the widget. The page owns the
     feed store and the send handler; this component owns the rendering. -->
<script lang="ts">
  import { Filter, ArrowUp, ArrowDown, Binary, Download, Trash2, Eraser, WrapText, Clock, Send } from '@lucide/svelte';
  import { parseAnsi, sanitizeConsoleHtml, highlightMatches, matchesQuery, nearBottom, stickToBottom, collapseRuns } from '$lib/console';
  import { cn } from '$lib/utils';
  import type { FeedLine, CollapsedLine } from '$lib/console';

  let {
    title,
    lines,
    heightKey = '',
    emptyHint = '> Console output appears here…',
    onclear,
    onsend,
    canSend = false,
    sendPlaceholder = 'Enter command…',
  }: {
    title: string;
    lines: FeedLine[];
    /** Persisted-height key; two widgets on one page can differ. */
    heightKey?: string;
    emptyHint?: string;
    onclear?: () => void;
    onsend?: (cmd: string) => Promise<void> | void;
    canSend?: boolean;
    sendPlaceholder?: string;
  } = $props();

  function loadSetting<T>(key: string, def: T): T {
    if (typeof localStorage === 'undefined') return def;
    try { return JSON.parse(localStorage.getItem(key) || 'null') ?? def; }
    catch { return def; }
  }
  function saveSetting(key: string, value: unknown) {
    if (typeof localStorage !== 'undefined') localStorage.setItem(key, JSON.stringify(value));
  }

  // Intentionally captured once: a terminal instance never changes identity.
  // svelte-ignore state_referenced_locally
  const storeKey = `op_term_${heightKey || title}`;

  // ─── toolbar state (all persisted) ─────────────────────────────────────────
  let filterText = $state(loadSetting(`${storeKey}_filter`, ''));
  let useRegex = $state(loadSetting(`${storeKey}_regex`, false));
  let levelFilter = $state(loadSetting(`${storeKey}_level`, ''));
  let autoScroll = $state(loadSetting(`${storeKey}_scroll`, true));
  let wrap = $state(loadSetting(`${storeKey}_wrap`, true));
  let timestamps = $state(loadSetting(`${storeKey}_ts`, false));
  $effect(() => { saveSetting(`${storeKey}_filter`, filterText); });
  $effect(() => { saveSetting(`${storeKey}_regex`, useRegex); });
  $effect(() => { saveSetting(`${storeKey}_level`, levelFilter); });
  $effect(() => { saveSetting(`${storeKey}_scroll`, autoScroll); });
  $effect(() => { saveSetting(`${storeKey}_wrap`, wrap); });
  $effect(() => { saveSetting(`${storeKey}_ts`, timestamps); });

  // ─── stick / freeze ────────────────────────────────────────────────────────
  // Follow new output only while the reader is at the bottom. Scrolling up
  // FREEZES the rendered view: incoming bursts accumulate invisibly (counted
  // in the jump pill) instead of shifting the text under the reader's eyes.
  let stick = $state(true);
  let frozenAt = $state(0);
  let terminalEl = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (stick) frozenAt = lines.length;
  });

  let renderList = $derived(stick ? lines : lines.slice(0, frozenAt));
  let newCount = $derived(Math.max(0, lines.length - frozenAt));

  function onTerminalScroll() {
    if (!terminalEl) return;
    stick = nearBottom(terminalEl);
  }

  function jumpToLatest() {
    stick = true;
    if (terminalEl) stickToBottom(terminalEl);
  }

  // Runs after the DOM update, so scrollHeight is final. While frozen the
  // rendered length never changes, so this fires but no-ops.
  $effect(() => {
    void visibleRuns.length;
    if (!autoScroll || !stick || !terminalEl) return;
    stickToBottom(terminalEl);
  });

  // ─── filtering + match navigation ──────────────────────────────────────────
  let filtered = $derived.by(() => {
    const out: FeedLine[] = [];
    for (const l of lines) {
      if (levelFilter && l.level !== levelFilter) continue;
      if (filterText && !matchesQuery(l.text, filterText, useRegex)) continue;
      out.push(l);
    }
    return out;
  });
  // The view the user scrolls: frozen slices the UNFILTERED feed so nothing
  // shifts while reading; live rendering applies the filter. Consecutive
  // identical lines collapse into runs (×N badge) — computed from the
  // actually rendered slice, so counts are always exact and never split
  // across freeze boundaries. Match navigation walks runs, not raw lines.
  let filteredRuns = $derived(collapseRuns(filtered));
  let visibleRuns = $derived(stick ? filteredRuns : collapseRuns(renderList));

  let currentMatch = $state(-1);
  let matchIds = $derived(stick ? filteredRuns.map((f) => f.id) : []);
  let matchCount = $derived(matchIds.length);

  function navigateMatch(dir: -1 | 1) {
    if (matchCount === 0) return;
    currentMatch = (currentMatch + dir + matchCount) % matchCount;
    const id = matchIds[currentMatch];
    const el = terminalEl?.querySelector(`[data-line-id="${id}"]`) as HTMLElement | null;
    if (el) {
      el.scrollIntoView({ block: 'center' });
      el.classList.add('console-match-active');
      setTimeout(() => el.classList.remove('console-match-active'), 1500);
    }
  }

  function filterActive(): boolean {
    return filterText.length > 0 || levelFilter.length > 0;
  }

  // Rendered HTML is memoized per (line text, filter, regex mode): typing in
  // the filter re-derives the list on every keystroke, and without the cache
  // that rebuilt up to 2000 ANSI parses + {@html} strings each time.
  const renderCache = new Map<string, string>();
  function renderLine(text: string): string {
    const key = `${useRegex ? 'R' : 'S'}\u0000${filterText}\u0000${text}`;
    let html = renderCache.get(key);
    if (html === undefined) {
      // Sanitize AFTER the ANSI parse: ansi_up emits real <a href> for
      // OSC-8 sequences, and console text is attacker-influenced.
      html = sanitizeConsoleHtml(parseAnsi(text));
      if (filterText) html = highlightMatches(html, filterText, useRegex);
      if (renderCache.size >= 4000) renderCache.clear();
      renderCache.set(key, html);
    }
    return html;
  }

  function timeOf(line: FeedLine): string {
    if (!line.timestamp) return '';
    return new Date(line.timestamp * 1000).toLocaleTimeString('en-GB', { hour12: false });
  }

  function downloadLog() {
    const text = lines.map((l) => l.text).join('\n');
    const blob = new Blob([text], { type: 'text/plain' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${title}-${new Date().toISOString().slice(0, 19)}.log`;
    a.click();
    URL.revokeObjectURL(url);
  }

  // ─── adaptive + drag-resizable height ──────────────────────────────────────
  let heightPx = $state<number | null>(loadSetting(`${storeKey}_h`, null));
  let surfaceEl = $state<HTMLDivElement | null>(null);
  let dragging = $state(false);

  function onResizeStart(e: PointerEvent) {
    const startEl = surfaceEl;
    if (!startEl || dragging) return;
    dragging = true;
    const startY = e.clientY;
    const startH = startEl.getBoundingClientRect().height;
    const max = Math.max(220, Math.floor(window.innerHeight * 0.85));
    const move = (ev: PointerEvent) => {
      heightPx = Math.round(Math.min(max, Math.max(180, startH + (startY - ev.clientY))));
    };
    const up = () => {
      dragging = false;
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      saveSetting(`${storeKey}_h`, heightPx);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    e.preventDefault();
  }

  const heightStyle = $derived(
    heightPx ? `${heightPx}px` : 'clamp(260px, calc(100vh - 340px), 72vh)'
  );

  // ─── command input with history ────────────────────────────────────────────
  let input = $state('');
  let commandHistory: string[] = [];
  let historyIdx = $state(-1);

  async function send() {
    const cmd = input.trim();
    if (!cmd || !onsend) return;
    commandHistory.push(cmd);
    historyIdx = -1;
    input = '';
    try {
      await onsend(cmd);
    } catch { /* the page's handler reports its own errors */ }
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === 'Enter') { void send(); return; }
    if (!onsend) return;
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (commandHistory.length === 0) return;
      historyIdx = Math.min(historyIdx + 1, commandHistory.length - 1);
      input = commandHistory[commandHistory.length - 1 - historyIdx];
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      historyIdx = Math.max(historyIdx - 1, -1);
      input = historyIdx === -1 ? '' : commandHistory[commandHistory.length - 1 - historyIdx];
    }
  }

</script>

<div class="terminal-surface relative overflow-hidden">
  <!-- chrome -->
  <div class="border-b border-white/10 flex items-center gap-2 px-4 py-2">
    <span class="bg-error-500/80 h-2.5 w-2.5 rounded-full"></span>
    <span class="bg-warning-500/80 h-2.5 w-2.5 rounded-full"></span>
    <span class="bg-success-500/80 h-2.5 w-2.5 rounded-full"></span>
    <span class="text-surface-200 ml-2 font-mono text-xs tracking-wider uppercase">{title}</span>
    <span class="text-surface-400 text-xs font-mono">{lines.length} lines</span>
    {#if filterActive() && stick}
      <span class="text-surface-200 ml-auto text-xs font-mono">{filtered.length} / {lines.length}</span>
    {:else if newCount > 0}
      <span class="text-warning-300 ml-auto text-xs font-mono">+{newCount} frozen</span>
    {/if}
  </div>

  <!-- controls -->
  <div class="border-b border-white/5 flex flex-wrap items-center gap-2 bg-black/25 px-3 py-2">
    <div class="relative">
      <Filter size={12} class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-surface-400" />
      <input type="text" bind:value={filterText} placeholder="Filter" class="term-input w-40 pl-7" aria-label="Filter lines" />
    </div>
    <button type="button" onclick={() => (useRegex = !useRegex)} title={useRegex ? 'Regex mode on' : 'Regex mode off'}
            class={cn('term-btn', useRegex && 'is-on')} aria-pressed={useRegex}>
      <Binary size={12} />
    </button>
    <select bind:value={levelFilter} class="term-input w-auto" aria-label="Level filter">
      <option value="">All</option>
      <option value="error">Error</option>
      <option value="warn">Warn</option>
      <option value="info">Info</option>
      <option value="debug">Debug</option>
      <option value="local">Local</option>
    </select>

    {#if matchCount > 0}
      <div class="flex items-center gap-1 text-xs font-mono text-surface-300">
        <button type="button" onclick={() => navigateMatch(-1)} class="term-btn" title="Previous match"><ArrowUp size={12} /></button>
        <span class="w-14 text-center tabular-nums">{currentMatch + 1}/{matchCount}</span>
        <button type="button" onclick={() => navigateMatch(1)} class="term-btn" title="Next match"><ArrowDown size={12} /></button>
      </div>
    {/if}

    <div class="ml-auto flex flex-wrap items-center gap-1">
      <button type="button" onclick={() => (wrap = !wrap)} title={wrap ? 'Word wrap on' : 'Word wrap off (horizontal scroll)'}
              class={cn('term-btn', wrap && 'is-on')} aria-pressed={wrap}>
        <WrapText size={12} />
      </button>
      <button type="button" onclick={() => (timestamps = !timestamps)} title={timestamps ? 'Timestamps on' : 'Timestamps off'}
              class={cn('term-btn', timestamps && 'is-on')} aria-pressed={timestamps}>
        <Clock size={12} />
      </button>
      <button type="button" onclick={downloadLog} class="term-btn" title="Download log"><Download size={12} /></button>
      {#if onclear}
        <button type="button" onclick={onclear} class="term-btn" title="Clear view (backend history keeps flowing)"><Trash2 size={12} /></button>
      {/if}
      <label class="text-surface-200 ml-1 flex cursor-pointer select-none items-center gap-1.5 text-xs">
        <input type="checkbox" bind:checked={autoScroll} /> Follow
      </label>
    </div>
  </div>

  <!-- viewport -->
  <div bind:this={surfaceEl} class="relative" style="height: {heightStyle}">
    <div
      bind:this={terminalEl}
      onscroll={onTerminalScroll}
      class="terminal-container h-full overflow-y-auto p-4 font-terminal text-base leading-relaxed {wrap
        ? 'whitespace-pre-wrap break-words'
        : 'whitespace-pre'}"
    >
      {#each visibleRuns as f (f.id)}
        <div data-line-id={f.id}
             class={"leading-snug " + (
               f.level === 'error' ? 'terminal-line-error' :
               f.level === 'warn' ? 'terminal-line-warn' :
               f.level === 'debug' ? 'terminal-line-debug' :
               f.level === 'local' ? 'terminal-line-local' :
               'terminal-line-info'
             )}>
          {#if timestamps && timeOf(f)}<span class="text-surface-500 mr-2 select-none text-[0.8em]">{timeOf(f)}</span>{/if}{@html renderLine(f.text)}{#if f.count > 1}<span class="run-badge" title="Same line repeated {f.count} times in a row">× {f.count}</span>{/if}
        </div>
      {/each}
      {#if visibleRuns.length === 0}
        <div class="terminal-line-plain font-mono opacity-60">
          {filterActive() ? '> No matches' : emptyHint}
        </div>
      {/if}
    </div>
    {#if (!stick && lines.length > 0) || newCount > 0}
      <button type="button" onclick={jumpToLatest}
              class="absolute right-4 bottom-4 z-10 flex items-center gap-1.5 rounded border border-primary-400/60 bg-black/70 px-3 py-1.5 text-primary-200 text-xs font-semibold tracking-wider uppercase backdrop-blur transition-colors hover:border-primary-300">
        <ArrowDown size={12} />
        {newCount > 0 ? `Jump to latest (+${newCount})` : 'Jump to latest'}
      </button>
    {/if}
    <!-- drag handle: pull down/up to resize; persists per widget -->
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize terminal"
      class="absolute right-0 bottom-0 left-0 h-1.5 cursor-ns-resize transition-colors hover:bg-primary-500/40 {dragging ? 'bg-primary-500/60' : ''}"
      onpointerdown={onResizeStart}
    ></div>
  </div>

  <!-- command input -->
  {#if onsend && canSend}
    <div class="flex gap-2 border-t border-white/10 p-3">
      <input type="text" bind:value={input} onkeydown={onKeyDown}
             placeholder={sendPlaceholder}
             class="term-input flex-1 tracking-wider" aria-label={sendPlaceholder} />
      <button type="button" onclick={() => void send()} class="btn btn-primary gap-2">
        <Send size={13} /> Send
      </button>
    </div>
  {/if}
</div>

<style>
  .terminal-container {
    -webkit-font-smoothing: none;
    -moz-osx-font-smoothing: unset;
    font-smooth: never;
  }
  :global(.console-match) {
    background: rgb(var(--term-info) / 0.28);
    border-radius: 2px;
    outline: 1px solid rgb(var(--term-info) / 0.55);
  }
  .run-badge {
    display: inline-block;
    margin-left: 0.5rem;
    padding: 0 0.375rem;
    vertical-align: baseline;
    font-size: 10px;
    font-family: 'JetBrains Mono', 'VT323', monospace;
    border-radius: 2px;
    color: rgb(var(--term-info));
    background: rgb(var(--term-info) / 0.12);
    border: 1px solid rgb(var(--term-info) / 0.35);
  }
  :global(.console-match-active) {
    background: rgb(var(--term-info) / 0.15);
    outline: 2px solid rgb(var(--term-info) / 0.7);
    outline-offset: -2px;
  }
</style>
