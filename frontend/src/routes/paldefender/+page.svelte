<script lang="ts">
  /**
   * PalDefender: the anti-cheat mod's own page — what is installed, its REST
   * API, players with positions, moderation, messages and the MOTD, commands,
   * settings, Pal files and logs. Each area is a tab with its own URL
   * (`/paldefender?tab=logs`; the overview is the bare page). Only a tab the
   * account may see on this instance is offered. The overview is loaded once
   * and feeds the header and every tab. The page only has something to show
   * when the mod is installed in the active instance.
   */
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { serverStatus } from '$stores/index';
  import { pd, type PdOverview } from '$lib/paldefender/api';
  import { FileJson, Info, Users, Gavel, MessageSquare, MessageSquareText, PlugZap, TerminalSquare, Puzzle, Settings2, ScrollText, RefreshCw, ShieldCheck } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import OverviewPanel from '$lib/components/paldefender/OverviewPanel.svelte';
  import PlayersPanel from '$lib/components/paldefender/PlayersPanel.svelte';
  import ModerationPanel from '$lib/components/paldefender/ModerationPanel.svelte';
  import MessagesPanel from '$lib/components/paldefender/MessagesPanel.svelte';
  import MotdPanel from '$lib/components/paldefender/MotdPanel.svelte';
  import RestPanel from '$lib/components/paldefender/RestPanel.svelte';
  import CommandsPanel from '$lib/components/paldefender/CommandsPanel.svelte';
  import PalsPanel from '$lib/components/paldefender/PalsPanel.svelte';
  import ConfigPanel from '$lib/components/paldefender/ConfigPanel.svelte';
  import LogsPanel from '$lib/components/paldefender/LogsPanel.svelte';
  import type { TabItem } from '$components/ui/types';

  type Tab = 'overview' | 'players' | 'moderation' | 'messages' | 'motd' | 'rest' | 'commands' | 'pals' | 'settings' | 'logs';

  let overview = $state<PdOverview | null>(null);
  let missing = $state(false);
  let error = $state('');
  let loading = $state(true);
  let epoch = 0;

  async function load() {
    const mine = ++epoch;
    loading = true;
    missing = false;
    error = '';
    try {
      const o = await pd.overview();
      if (mine === epoch) overview = o;
    } catch (e: any) {
      if (mine !== epoch) return;
      if (String(e.message).includes('not installed')) missing = true;
      else error = e.message;
    }
    if (mine === epoch) loading = false;
  }

  $effect(() => {
    $activeInstance?.id;
    void load();
  });

  // Each tab names the permission its data needs; the rest is not offered.
  type Area = TabItem<Tab> & { perm: string };
  const AREAS: Area[] = [
    { id: 'overview', label: 'Overview', icon: Info, perm: 'MODS_VIEW' },
    { id: 'players', label: 'Players', icon: Users, perm: 'PLAYERS_VIEW' },
    { id: 'moderation', label: 'Moderation', icon: Gavel, perm: 'PLAYERS_VIEW' },
    { id: 'messages', label: 'Messages', icon: MessageSquare, perm: 'CONSOLE_SEND' },
    { id: 'motd', label: 'MOTD', icon: MessageSquareText, perm: 'MODS_VIEW' },
    { id: 'rest', label: 'REST API', icon: PlugZap, perm: 'MODS_VIEW' },
    { id: 'commands', label: 'Commands', icon: TerminalSquare, perm: 'MODS_VIEW' },
    { id: 'pals', label: 'Pals', icon: Puzzle, perm: 'MODS_VIEW' },
    { id: 'settings', label: 'Settings', icon: Settings2, perm: 'MODS_VIEW' },
    { id: 'logs', label: 'Logs', icon: ScrollText, perm: 'CONSOLE_VIEW' },
  ];
  const tabs = $derived(AREAS.filter((t) => $activePermissions.includes(t.perm)));
  // `/paldefender?tab=logs`; the first tab the account may see is the bare page.
  const tab = $derived(tabId(page.url, tabs));

  // The page's areas were single-page tabs once (`/paldefender#players`)
  // and sub-routes after that (`/paldefender/players`, which redirect here).
  onMount(() => {
    const fromHash = location.hash.slice(1);
    if (fromHash === 'overview') history.replaceState(history.state, '', '/paldefender');
    else if (AREAS.some((a) => a.id === fromHash)) goto(`/paldefender?tab=${fromHash}`, { replaceState: true });
  });

  // These go through the mod's REST API, which has to be on and running.
  const needsRest = $derived(['players', 'moderation', 'messages'].includes(tab));
</script>

<div class="page">
  <PageHeader title="PalDefender" subtitle={$activeInstance?.name}>
    {#snippet meta()}
      {#if overview}
        <p class="text-muted mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
          <span class="flex items-center gap-1.5"><span class="status-dot {$serverStatus.status}"></span>{$serverStatus.status}</span>
          <span class="font-mono">v{overview.version ?? '?'}</span>
          <span class={overview.loadable ? 'text-success-300' : 'text-error-300'}>{overview.loadable ? 'installed and loadable' : 'installed, will not load'}</span>
          {#if overview.proxy_dll}<span class="font-mono">proxy {overview.proxy_dll}.dll</span>{/if}
        </p>
      {/if}
    {/snippet}
    {#snippet actions()}
      <button type="button" onclick={load} class="btn btn-neutral btn-sm gap-2"><RefreshCw size={13} /> Refresh</button>
    {/snippet}
  </PageHeader>

  {#if loading && !overview && !missing}
    <div class="card h-40 animate-pulse"></div>
  {:else if missing}
    <EmptyState icon={FileJson} title="PalDefender is not installed on this server">
      <p class="leading-relaxed">
        Everything on this page works only when the mod is in the server files. Put
        <code>PalDefender.dll</code> and its proxy DLL (<code>d3d9.dll</code> or <code>version.dll</code>) into
        <code>Pal/Binaries/Win64</code> — upload the release zip on the
        <a href="/mods" class="text-primary-400 hover:underline">Mods</a> page or copy it in through
        <a href="/files" class="text-primary-400 hover:underline">Files</a> — then start the server once.
      </p>
    </EmptyState>
  {:else if error}
    <Callout tone="danger">{error}</Callout>
  {:else if tabs.length === 0}
    <EmptyState icon={ShieldCheck} title="Nothing to show here">
      <p>You need <code>MODS_VIEW</code> on this instance.</p>
    </EmptyState>
  {:else}
    <Tabs {tabs} param="tab" label="PalDefender areas" />

    {#if needsRest && overview && !(overview.rest.enabled && overview.running)}
      <Callout tone="warning">
        {#if !overview.rest.enabled}
          PalDefender's REST API is switched off — players, moderation and messages go through it.
          <a href="/paldefender?tab=rest">Enable it on the REST API tab</a>, then restart the server.
        {:else}
          The server is not running — PalDefender only answers while it is.
        {/if}
      </Callout>
    {/if}

    {#if tab === 'overview'}
      {#if overview}<OverviewPanel overview={overview} />{/if}
    {:else if tab === 'players'}
      <PlayersPanel />
    {:else if tab === 'moderation'}
      <ModerationPanel />
    {:else if tab === 'messages'}
      <MessagesPanel />
    {:else if tab === 'motd'}
      <MotdPanel />
    {:else if tab === 'rest'}
      <RestPanel />
    {:else if tab === 'commands'}
      <CommandsPanel />
    {:else if tab === 'pals'}
      <PalsPanel />
    {:else if tab === 'settings'}
      <ConfigPanel />
    {:else}
      <LogsPanel restLog={!!overview?.logs.restapi} />
    {/if}
  {/if}
</div>
