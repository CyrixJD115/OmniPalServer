<script lang="ts">
  /**
   * PalDefender: the anti-cheat mod's own section — status, its REST API,
   * players with positions, moderation, messages and the MOTD, commands,
   * settings, Pal files and logs. One page per area (a sub-route), so each
   * loads only its own data and can be linked to; the overview is loaded
   * here once and shared with every page. The section only has something to
   * show when the mod is installed in the active instance.
   */
  import { onMount } from 'svelte';
  import { setContext } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/stores';
  import { writable, type Writable } from 'svelte/store';
  import { activeInstanceId, activeInstance, activePermissions } from '$stores/instances';
  import { serverStatus } from '$stores/index';
  import { pd, type PdOverview } from '$lib/paldefender/api';
  import { OVERVIEW_KEY } from '$lib/paldefender/context';
  import { FileJson, Info, Users, Gavel, MessageSquare, MessageSquareText, PlugZap, TerminalSquare, Puzzle, Settings2, ScrollText, RefreshCw } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import type { TabItem } from '$components/ui/types';

  let { children }: { children: import('svelte').Snippet } = $props();

  /** The overview, shared with every page of this section. */
  const overview: Writable<PdOverview | null> = writable(null);
  setContext(OVERVIEW_KEY, overview);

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
      if (mine === epoch) overview.set(o);
    } catch (e: any) {
      if (mine !== epoch) return;
      if (String(e.message).includes('not installed')) missing = true;
      else error = e.message;
    }
    if (mine === epoch) loading = false;
  }

  $effect(() => {
    $activeInstanceId;
    void load();
  });

  // Each page names the permission its data needs; the rest is not offered.
  type Area = TabItem & { perm: string };
  const AREAS: Area[] = [
    { id: 'overview', label: 'Overview', href: '/paldefender', icon: Info, perm: 'MODS_VIEW' },
    { id: 'players', label: 'Players', href: '/paldefender/players', icon: Users, perm: 'PLAYERS_VIEW' },
    { id: 'moderation', label: 'Moderation', href: '/paldefender/moderation', icon: Gavel, perm: 'PLAYERS_VIEW' },
    { id: 'messages', label: 'Messages', href: '/paldefender/messages', icon: MessageSquare, perm: 'CONSOLE_SEND' },
    { id: 'motd', label: 'MOTD', href: '/paldefender/motd', icon: MessageSquareText, perm: 'MODS_VIEW' },
    { id: 'rest', label: 'REST API', href: '/paldefender/rest', icon: PlugZap, perm: 'MODS_VIEW' },
    { id: 'commands', label: 'Commands', href: '/paldefender/commands', icon: TerminalSquare, perm: 'MODS_VIEW' },
    { id: 'pals', label: 'Pals', href: '/paldefender/pals', icon: Puzzle, perm: 'MODS_VIEW' },
    { id: 'settings', label: 'Settings', href: '/paldefender/settings', icon: Settings2, perm: 'MODS_VIEW' },
    { id: 'logs', label: 'Logs', href: '/paldefender/logs', icon: ScrollText, perm: 'FILES_VIEW' },
  ];
  const tabs = $derived(AREAS.filter((t) => $activePermissions.includes(t.perm)));

  // The old single-page tabs live on as sub-routes: `/paldefender#players`.
  onMount(() => {
    const fromHash = location.hash.slice(1);
    const area = AREAS.find((a) => a.id === fromHash);
    if (fromHash === 'overview') history.replaceState(history.state, '', '/paldefender');
    else if (area) goto(area.href!, { replaceState: true });
  });

  // A page whose permission the account lacks on this instance.
  const area = $derived(AREAS.find((a) => $page.url.pathname.replace(/\/$/, '') === a.href));
  const forbidden = $derived(area && !$activePermissions.includes(area.perm) ? area.perm : '');

  const needsRest = $derived(
    area !== undefined && area !== AREAS[0] && ['players', 'moderation', 'messages'].includes(area.id),
  );
</script>

<div class="page">
  <PageHeader title="PalDefender" subtitle={$activeInstance?.name}>
    {#snippet meta()}
      {#if $overview}
        <p class="text-muted mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
          <span class="flex items-center gap-1.5"><span class="status-dot {$serverStatus.status}"></span>{$serverStatus.status}</span>
          <span class="font-mono">v{$overview.version ?? '?'}</span>
          <span class={$overview.loadable ? 'text-success-300' : 'text-error-300'}>{$overview.loadable ? 'installed and loadable' : 'installed, will not load'}</span>
          {#if $overview.proxy_dll}<span class="font-mono">proxy {$overview.proxy_dll}.dll</span>{/if}
        </p>
      {/if}
    {/snippet}
    {#snippet actions()}
      <button type="button" onclick={load} disabled={loading} class="btn btn-neutral btn-sm gap-2"><RefreshCw size={13} /> Refresh</button>
    {/snippet}
  </PageHeader>

  {#if loading && !$overview && !missing}
    <div class="card h-40 animate-pulse"></div>
  {:else if missing}
    <EmptyState icon={FileJson} title="PalDefender is not installed on this server">
      <p class="leading-relaxed">
        Everything in this section works only when the mod is in the server files. Put
        <code>PalDefender.dll</code> and its proxy DLL (<code>d3d9.dll</code> or <code>version.dll</code>) into
        <code>Pal/Binaries/Win64</code> — upload the release zip on the
        <a href="/mods" class="text-primary-400 hover:underline">Mods</a> page or copy it in through
        <a href="/files" class="text-primary-400 hover:underline">Files</a> — then start the server once.
      </p>
    </EmptyState>
  {:else if error}
    <Callout tone="danger">{error}</Callout>
  {:else}
    <Tabs {tabs} label="PalDefender areas" />

    {#if forbidden}
      <Callout tone="info">You need <code>{forbidden}</code> on this instance for this page.</Callout>
    {:else}
      {#if needsRest && $overview && !($overview.rest.enabled && $serverStatus.status === 'running')}
        <Callout tone="warning">
          {#if !$overview.rest.enabled}
            PalDefender's REST API is switched off — players, moderation and messages go through it.
            <a href="/paldefender/rest">Enable it on the REST API page</a>, then restart the server.
          {:else}
            The server is not running — PalDefender only answers while it is.
          {/if}
        </Callout>
      {/if}
      {@render children()}
    {/if}
  {/if}
</div>
