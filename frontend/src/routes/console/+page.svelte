<!-- Console: the instance's server console (shared Terminal widget) plus the
     error-tracking tab. The terminal owns filters, ANSI rendering, match
     navigation, scroll behavior, and the command input; the layout owns the
     feed store and its websocket, so this page only renders store state —
     auto-subscriptions ($consoleLines, $errorStats) replace the manual
     subscribes that used to leak one per visit. -->
<script lang="ts">
  import { consoleLines, errorStats, serverStatus, isServerRunning, isServerUp, playersHint } from '$stores/index';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { AlertTriangle, Play, RotateCw, Square, TerminalSquare, ScrollText, ShieldCheck } from '@lucide/svelte';
  import Terminal from '$lib/components/terminal/Terminal.svelte';
  import type { ErrorStat } from '$types/index';

  function loadSetting<T>(key: string, def: T): T {
    if (typeof localStorage === 'undefined') return def;
    try { return JSON.parse(localStorage.getItem(key) || 'null') ?? def; }
    catch { return def; }
  }
  function saveSetting(key: string, value: unknown) {
    if (typeof localStorage !== 'undefined') localStorage.setItem(key, JSON.stringify(value));
  }

  let tab = $state<'console' | 'errors' | 'ue4ss' | 'paldefender'>(
    loadSetting('op_console_tab', 'console' as string) === 'errors' ? 'errors' : 'console'
  );
  $effect(() => { saveSetting('op_console_tab', tab); });

  async function send(cmd: string) {
    // Palworld's console takes no stdin; the only "command" is an in-game
    // announcement through the game REST API.
    try {
      await api.announce(cmd);
      addToast('Announced in-game', 'success');
    } catch (e: any) {
      addToast(`Announce failed: ${e.message}`, 'error');
    }
  }

  function clearLines() {
    consoleLines.clear();
    addToast('Console cleared', 'info');
  }

  let acting = $state<string | null>(null);

  async function act(action: string) {
    acting = action;
    try {
      const res = await api.activeAction(action as 'start' | 'stop' | 'kill' | 'restart' | 'update');
      const hint = playersHint(res.players_online);
      const disconnects = hint && (action === 'restart' || action === 'stop' || action === 'kill');
      addToast(disconnects ? `${res.message} — ${hint}.` : res.message, res.success ? 'success' : 'error', disconnects ? 7000 : 4000);
      // No refetch-and-set here: the console websocket pushes status
      // transitions (type "status"), which the layout folds into the store.
    } catch (e: any) {
      addToast(`Action failed: ${e.message}`, 'error');
    }
    acting = null;
  }

  const errors = $derived($errorStats);
  const errorCount = $derived(errors.reduce((a, e) => a + e.count, 0));

  let errorSortKey = $state<'count' | 'signature' | 'last_seen'>('count');
  let errorSortDir = $state<'desc' | 'asc'>('desc');

  let sortedErrors = $derived(
    [...errors].sort((a, b) => {
      const dir = errorSortDir === 'desc' ? -1 : 1;
      if (errorSortKey === 'count') return (a.count - b.count) * dir;
      if (errorSortKey === 'last_seen') return (a.last_seen - b.last_seen) * dir;
      return a.signature.localeCompare(b.signature) * dir;
    })
  );

  function toggleSort(key: typeof errorSortKey) {
    if (errorSortKey === key) {
      errorSortDir = errorSortDir === 'desc' ? 'asc' : 'desc';
    } else {
      errorSortKey = key;
      errorSortDir = 'desc';
    }
  }

  function sortArrow(key: typeof errorSortKey): string {
    if (errorSortKey !== key) return '';
    return errorSortDir === 'desc' ? ' ↓' : ' ↑';
  }

  function formatTime(ts: number): string {
    return new Date(ts * 1000).toLocaleTimeString();
  }

  const instanceId = $derived($activeInstance?.id ?? '');
  const ue4ssEnabled = $derived($activeInstance?.palworld?.enable_ue4ss === true);
  const tabs = $derived([
    { id: 'console' as const, label: 'Console', icon: TerminalSquare, count: null as number | null },
    // UE4SS writes UE4SS.log into the server files whenever it is enabled.
    ...(ue4ssEnabled
      ? [{ id: 'ue4ss' as const, label: 'UE4SS', icon: ScrollText, count: null as number | null }]
      : []),
    { id: 'paldefender' as const, label: 'PalDefender', icon: ShieldCheck, count: null as number | null },
    { id: 'errors' as const, label: 'Errors', icon: AlertTriangle, count: errorCount },
  ]);

  // ---- UE4SS.log / PalDefender log streams (polled file tails) ----
  // The game writes both into the server files; the files/tail endpoint
  // reads the last N bytes through docker, so no PTY or extra stream is
  // needed. Content REPLACES each poll: stateless, no offset math.
  let logTab = $state<'ue4ss' | 'paldefender' | 'paldefenderRest'>('ue4ss');
  let logContent = $state('');
  let logMeta = $state<{ size: number; truncated: boolean; path: string } | null>(null);
  let logError = $state('');
  let logLoading = $state(false);
  let logPaneEl: HTMLElement | null = $state(null);
  let logPoll: ReturnType<typeof setInterval> | undefined;
  let logEpoch = 0;

  // PalDefender writes its REST API output either into its main log or,
  // on some builds, into Logs/RESTAPI — the file that explains a REST call.
  const PD_LOGS = 'Pal/Binaries/Win64/PalDefender/Logs';
  const LOG_TARGETS = {
    ue4ss: { path: 'Pal/Binaries/Win64/UE4SS.log' },
    paldefender: { latestDir: PD_LOGS },
    paldefenderRest: { latestDir: `${PD_LOGS}/RESTAPI` },
  } as const;

  async function pollLog() {
    if (!instanceId || document.hidden) return;
    const mine = ++logEpoch;
    logLoading = logContent === '';
    try {
      const t = LOG_TARGETS[logTab];
      const res = 'path' in t
        ? await api.tailExplorer(instanceId, t.path, 48 * 1024)
        : await api.tailExplorerLatest(instanceId, t.latestDir, 48 * 1024);
      if (mine !== logEpoch) return;
      logError = '';
      logMeta = { size: res.size, truncated: res.truncated, path: res.path };
      const next = res.content;
      // Auto-scroll only when the pane already sits at the bottom.
      const stick = !logPaneEl || logPaneEl.scrollTop + logPaneEl.clientHeight >= logPaneEl.scrollHeight - 24;
      logContent = next;
      if (stick) requestAnimationFrame(() => { if (logPaneEl) logPaneEl.scrollTop = logPaneEl.scrollHeight; });
    } catch (e: any) {
      if (mine !== logEpoch) return;
      const msg: string = e.message ?? '';
      logError = msg.includes('404') || msg.includes('No log files')
        ? (logTab === 'ue4ss'
          ? 'UE4SS.log does not exist yet — it appears once UE4SS has loaded (enable UE4SS, restart, load a world).'
          : logTab === 'paldefenderRest'
          ? 'No REST API log on this build — PalDefender writes its REST output into the main log unless Logs/RESTAPI exists.'
          : 'No PalDefender log yet — PalDefender writes Logs/*.log once it is installed and loaded.')
        : msg;
      logContent = '';
      logMeta = null;
    } finally {
      if (mine === logEpoch) logLoading = false;
    }
  }

  // Poll only while a log tab is open; switching tabs or instances resets.
  $effect(() => {
    if (tab !== 'ue4ss' && tab !== 'paldefender') return;
    // A chosen PalDefender log (main / REST API) survives a tab switch.
    const next = tab === 'ue4ss' ? 'ue4ss' : logTab === 'ue4ss' ? 'paldefender' : logTab;
    const wasOther = logTab !== next;
    logTab = next;
    if (wasOther) { logContent = ''; logMeta = null; logError = ''; }
    void pollLog();
    logPoll = setInterval(pollLog, 2000);
    return () => { if (logPoll) clearInterval(logPoll); };
  });
  $effect(() => {
    instanceId;
    logContent = ''; logMeta = null; logError = '';
  });
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">Console{#if $activeInstance} <span class="text-deep-400 text-sm">· {$activeInstance.name}</span>{/if}</h1>
      <div class="accent-divider mt-2 w-32"></div>
    </div>
    <div class="flex flex-wrap items-center justify-end gap-3 text-xs">
      <span class="{$isServerRunning ? 'badge-running' : 'badge-stopped'} !text-[9px] !py-0.5 inline-flex items-center gap-1.5">
        <span class="w-1.5 h-1.5 rounded-full {$isServerRunning ? 'bg-teal-400 animate-pulse' : 'bg-deep-400'}"></span>
        {$serverStatus.status}{#if $isServerRunning && $serverStatus.build_id}<span class="font-mono opacity-70 hidden sm:inline">· build {$serverStatus.build_id}</span>{/if}
      </span>
      {#if $activePermissions.includes('SERVER_MANAGE')}
        <div class="flex gap-2 flex-wrap justify-end">
          <button onclick={() => act('start')} disabled={$isServerUp || acting !== null}
                  class="btn-success flex items-center gap-2 text-xs">
            <Play size={14} /> {acting === 'start' ? 'Starting...' : 'Start'}
          </button>
          <!-- Restart needs a world that is up; Stop stays available while a
               start or restart is on its way so it can still be cut short. -->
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
  </div>

  <!-- What the last lifecycle action is doing. A restart reads "in progress"
       until the new server's world has answered the readiness probe. -->
  {#if $serverStatus.action}
    {#if $serverStatus.action.state === 'running'}
      <div class="card border-l-4 border-pal-500 text-xs text-deep-200 flex items-center gap-2" title={$serverStatus.action.id}>
        <RotateCw size={13} class="text-pal-300 animate-spin" />
        <span><b class="text-strong">{$serverStatus.action.kind}</b> in progress since {new Date($serverStatus.action.requested_at * 1000).toLocaleTimeString()} —
          the game REST API is not relayed until the new world is ready.</span>
      </div>
    {:else if $serverStatus.action.state === 'failed'}
      <div class="card border-l-4 border-red-500 text-xs text-red-200" title={$serverStatus.action.id}>{$serverStatus.action.message}</div>
    {/if}
  {/if}

  <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px" role="tablist" aria-label="Console views">
    {#each tabs as t (t.id)}
      <button role="tab" aria-selected={tab === t.id} onclick={() => (tab = t.id)}
              class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t flex items-center gap-1.5
                     {tab === t.id ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
        <t.icon size={12} class={t.id === 'errors' && errorCount > 0 ? 'text-red-400' : ''} />
        {t.label}
        {#if t.count !== null}<span class="font-normal {errorCount > 0 ? 'text-red-400' : 'text-deep-400'}">({t.count})</span>{/if}
      </button>
    {/each}
  </div>

  {#if tab === 'console'}
    <Terminal
      title="server-console"
      heightKey="console"
      lines={$consoleLines}
      emptyHint={$isServerRunning ? '> Console output appears here...' : '> The server is stopped — start it to see console output.'}
      onclear={clearLines}
      onsend={send}
      canSend={$activePermissions.includes('CONSOLE_SEND')}
      sendPlaceholder="Announce in-game…"
    />
  {:else if tab === 'ue4ss' || tab === 'paldefender'}
    <div class="card">
      <div class="flex flex-wrap items-center justify-between gap-2 mb-2">
        <h2 class="card-header !mb-0 flex items-center gap-2 flex-wrap">
          {#if tab === 'ue4ss'}<ScrollText size={13} class="text-pal-400" /> UE4SS.log{:else}<ShieldCheck size={13} class="text-teal-400" /> PalDefender log{/if}
          {#if tab === 'paldefender'}
            <select bind:value={logTab} aria-label="PalDefender log" class="input text-[10px] py-0.5 px-1.5 font-sans normal-case tracking-normal">
              <option value="paldefender">main log</option>
              <option value="paldefenderRest">REST API log</option>
            </select>
          {/if}
          <span class="text-[10px] normal-case tracking-normal text-deep-400 font-sans">server files · {logMeta?.path ?? (tab === 'ue4ss' ? 'Pal/Binaries/Win64/UE4SS.log' : 'PalDefender/Logs (newest)')}</span>
        </h2>
        <div class="flex items-center gap-2 text-[10px] text-deep-400">
          {#if logMeta?.truncated}<span>showing the last {Math.round((logMeta.size > 49152 ? 49152 : logMeta.size) / 1024)} KiB</span>{/if}
          <span class="flex items-center gap-1"><span class="status-dot running"></span> polls every 2s</span>
          <button class="btn-ghost p-1" title="Refresh now" onclick={() => void pollLog()}><RotateCw size={12} /></button>
        </div>
      </div>
      {#if logLoading && !logContent}
        <div class="py-8 text-center text-xs text-deep-400">Loading log…</div>
      {:else if logError}
        <div class="py-8 text-center text-xs text-deep-400 px-4">{logError}</div>
      {:else}
        <div
          bind:this={logPaneEl}
          class="border-2 border-deep-600/40 bg-black/40 font-mono text-[11px] leading-5 overflow-auto max-h-[55vh] p-3 whitespace-pre-wrap break-all text-deep-200"
        >{logContent || '…empty'}</div>
      {/if}
    </div>
  {:else}
    <div class="card">
      <div class="flex items-center justify-between mb-3">
        <h2 class="card-header !mb-0 flex items-center gap-2"><AlertTriangle size={13} class="text-red-400" /> Error Tracking</h2>
        <span class="text-xs text-deep-400 font-mono">{errorCount} total</span>
      </div>
      {#if sortedErrors.length === 0}
        <p class="text-xs text-deep-400 py-6 text-center uppercase tracking-wider">No errors tracked yet</p>
      {:else}
        <div class="overflow-x-auto">
          <table class="w-full text-[11px] font-mono">
            <thead>
              <tr class="border-b border-deep-600/20 text-deep-400">
                <th class="text-left px-3 py-1.5">
                  <button class="uppercase tracking-wider hover:text-strong transition-colors" onclick={() => toggleSort('signature')}>Signature{sortArrow('signature')}</button>
                </th>
                <th class="text-right px-3 py-1.5 w-16">
                  <button class="uppercase tracking-wider hover:text-strong transition-colors" onclick={() => toggleSort('count')}>Count{sortArrow('count')}</button>
                </th>
                <th class="text-right px-3 py-1.5 w-24">
                  <button class="uppercase tracking-wider hover:text-strong transition-colors" onclick={() => toggleSort('last_seen')}>Last{sortArrow('last_seen')}</button>
                </th>
              </tr>
            </thead>
            <tbody>
              {#each sortedErrors as err (err.signature)}
                <tr class="border-b border-deep-600/10 hover:bg-red-950/20 transition-colors">
                  <td class="px-3 py-1 text-red-300 truncate max-w-[400px]" title={err.signature}>{err.signature}</td>
                  <td class="px-3 py-1 text-right text-red-400 font-bold">{err.count}</td>
                  <td class="px-3 py-1 text-right text-deep-400">{formatTime(err.last_seen)}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <p class="mt-3 text-[10px] text-deep-400">Repeated console errors are folded into signatures as the server runs; they reset on restart.</p>
      {/if}
    </div>
  {/if}
</div>
