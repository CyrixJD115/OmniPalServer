<script lang="ts">
  /**
   * Console: the instance's server console (the shared Terminal widget), the
   * UE4SS log, and the error-tracking tab. The terminal owns filters, ANSI
   * rendering, match navigation, scroll behavior and the command input; the
   * layout owns the feed store and its websocket, so this page only renders
   * store state. PalDefender's logs live on PalDefender › Logs.
   */
  import { consoleLines, errorStats, serverStatus } from '$stores/index';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { TriangleAlert, Terminal as TerminalIcon, ScrollText, RotateCw } from '@lucide/svelte';
  import Terminal from '$lib/components/terminal/Terminal.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import ServerControls from '$components/ui/ServerControls.svelte';
  import LogTail from '$components/ui/LogTail.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import type { LogSource, TabItem } from '$components/ui/types';

  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';

  type Tab = 'console' | 'ue4ss' | 'errors';

  async function send(cmd: string) {
    // Palworld's console takes no stdin; the only "command" is an in-game
    // announcement through the game REST API.
    try {
      await api.announce(cmd);
      addToast('Announced in-game', 'success');
    } catch (e: any) {
      addToast(`Announce failed: ${e.message}`, 'error');
      throw e;
    }
  }

  function clearLines() {
    consoleLines.clear();
    addToast('Console cleared', 'info');
  }

  const errors = $derived($errorStats);
  const errorCount = $derived(errors.reduce((a, e) => a + e.count, 0));

  let errorSortKey = $state<'count' | 'signature' | 'last_seen'>('count');
  let errorSortDir = $state<'desc' | 'asc'>('desc');
  const sortedErrors = $derived(
    [...errors].sort((a, b) => {
      const dir = errorSortDir === 'desc' ? -1 : 1;
      if (errorSortKey === 'count') return (a.count - b.count) * dir;
      if (errorSortKey === 'last_seen') return (a.last_seen - b.last_seen) * dir;
      return a.signature.localeCompare(b.signature) * dir;
    }),
  );
  function toggleSort(key: typeof errorSortKey) {
    if (errorSortKey === key) errorSortDir = errorSortDir === 'desc' ? 'asc' : 'desc';
    else { errorSortKey = key; errorSortDir = 'desc'; }
  }
  const sortArrow = (key: typeof errorSortKey) => (errorSortKey !== key ? '' : errorSortDir === 'desc' ? ' ↓' : ' ↑');

  const instanceId = $derived($activeInstance?.id ?? '');
  // UE4SS writes UE4SS.log into the server files whenever it is enabled.
  const ue4ssEnabled = $derived($activeInstance?.palworld?.enable_ue4ss === true);
  const tabs = $derived<TabItem<Tab>[]>([
    { id: 'console', label: 'Console', icon: TerminalIcon },
    ...(ue4ssEnabled && $activePermissions.includes('FILES_VIEW') ? [{ id: 'ue4ss' as const, label: 'UE4SS log', icon: ScrollText }] : []),
    { id: 'errors', label: 'Errors', icon: TriangleAlert, count: errorCount },
  ]);
  // `/console?tab=ue4ss`; a tab the instance does not have (UE4SS off) is the console.
  const tab = $derived(tabId(page.url, tabs));

  const LOG_SOURCES: LogSource[] = [
    {
      id: 'ue4ss',
      label: 'UE4SS.log',
      path: 'Pal/Binaries/Win64/UE4SS.log',
      note: 'server files',
      missing: 'UE4SS.log does not exist yet — it appears once UE4SS has loaded (enable UE4SS, restart, load a world).',
    },
  ];

  const action = $derived($serverStatus.action ?? null);
</script>

<div class="page">
  <PageHeader title="Console" subtitle={$activeInstance?.name}>
    {#snippet meta()}
      <p class="text-muted mt-1 flex items-center gap-2 text-xs">
        <span class="flex items-center gap-1.5">
          <span class="status-dot {$serverStatus.status}"></span>{$serverStatus.status}
        </span>
        {#if $serverStatus.build_id}<span class="font-mono">build {$serverStatus.build_id}</span>{/if}
      </p>
    {/snippet}
    {#snippet actions()}
      <ServerControls />
    {/snippet}
  </PageHeader>

  <!-- What the last lifecycle action is doing. A restart reads "in progress"
       until the new server's world has answered the readiness probe. -->
  {#if action?.state === 'running'}
    <Callout tone="info">
      <span class="inline-flex items-center gap-2"><RotateCw size={13} class="animate-spin" />
        <b>{action.kind}</b> in progress since {new Date(action.requested_at * 1000).toLocaleTimeString()} —
        the game REST API is not relayed until the new world is ready.</span>
    </Callout>
  {:else if action?.state === 'failed'}
    <Callout tone="danger">{action.message}</Callout>
  {/if}

  <Tabs {tabs} param="tab" label="Console views" />

  {#if tab === 'console'}
    <Terminal
      title="server-console"
      heightKey="console"
      lines={$consoleLines}
      emptyHint={$serverStatus.status === 'running' ? '> Console output appears here…' : '> The server is stopped — start it to see console output.'}
      onclear={clearLines}
      onsend={send}
      canSend={$activePermissions.includes('CONSOLE_SEND') && $serverStatus.status === 'running'}
      sendPlaceholder="Announce in-game…"
    />
  {:else if tab === 'ue4ss'}
    <LogTail {instanceId} sources={LOG_SOURCES} />
  {:else}
    <div class="card">
      <div class="mb-3 flex items-center justify-between">
        <h2 class="card-header mb-0! flex items-center gap-2"><TriangleAlert size={14} class="text-error-400" /> Error tracking</h2>
        <span class="text-muted font-mono text-sm">{errorCount} total</span>
      </div>
      {#if sortedErrors.length === 0}
        <p class="text-muted py-6 text-center text-sm">No errors tracked yet</p>
      {:else}
        <div class="overflow-x-auto">
          <table class="data-table font-mono">
            <thead>
              <tr>
                <th><button type="button" class="hover:text-surface-50 cursor-pointer uppercase" onclick={() => toggleSort('signature')}>Signature{sortArrow('signature')}</button></th>
                <th class="text-right"><button type="button" class="hover:text-surface-50 cursor-pointer uppercase" onclick={() => toggleSort('count')}>Count{sortArrow('count')}</button></th>
                <th class="text-right"><button type="button" class="hover:text-surface-50 cursor-pointer uppercase" onclick={() => toggleSort('last_seen')}>Last{sortArrow('last_seen')}</button></th>
              </tr>
            </thead>
            <tbody>
              {#each sortedErrors as err (err.signature)}
                <tr>
                  <td class="text-error-300 max-w-[28rem] truncate" title={err.signature}>{err.signature}</td>
                  <td class="text-error-400 text-right font-bold">{err.count}</td>
                  <td class="text-surface-300 text-right">{new Date(err.last_seen * 1000).toLocaleTimeString()}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <p class="hint mt-3">Repeated console errors are folded into signatures as the server runs; they reset on restart.</p>
      {/if}
    </div>
  {/if}
</div>

