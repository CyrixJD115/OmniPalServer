<script lang="ts">
  /**
   * PalDefender: the anti-cheat mod's own surface — status, its REST API,
   * players with positions, moderation, commands, settings, Pal files and
   * logs. The page only has something to show when the mod is installed in
   * the active instance; the sidebar offers it only then.
   */
  import { activeInstance, activePermissions } from '$stores/instances';
  import { serverStatus } from '$stores/index';
  import { pd, type PdOverview } from '$lib/paldefender/api';
  import OverviewTab from '$lib/components/paldefender/OverviewTab.svelte';
  import RestApiTab from '$lib/components/paldefender/RestApiTab.svelte';
  import PlayersTab from '$lib/components/paldefender/PlayersTab.svelte';
  import ModerationTab from '$lib/components/paldefender/ModerationTab.svelte';
  import CommandsTab from '$lib/components/paldefender/CommandsTab.svelte';
  import SettingsTab from '$lib/components/paldefender/SettingsTab.svelte';
  import PalsTab from '$lib/components/paldefender/PalsTab.svelte';
  import LogsTab from '$lib/components/paldefender/LogsTab.svelte';
  import { FileJson, Gavel, Info, Megaphone, PlugZap, Puzzle, ScrollText, Settings2, TerminalSquare, Users, RefreshCw } from '@lucide/svelte';

  type Tab = 'overview' | 'rest' | 'players' | 'moderation' | 'commands' | 'settings' | 'pals' | 'logs';

  let tab = $state<Tab>('overview');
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

  // Each tab names the permission its data needs; the rest is hidden.
  const tabs = $derived([
    { id: 'overview' as Tab, label: 'Overview', icon: Info, perm: 'MODS_VIEW' },
    { id: 'rest' as Tab, label: 'REST API', icon: PlugZap, perm: 'MODS_VIEW' },
    { id: 'players' as Tab, label: 'Players', icon: Users, perm: 'PLAYERS_VIEW' },
    { id: 'moderation' as Tab, label: 'Moderation', icon: Gavel, perm: 'PLAYERS_VIEW' },
    { id: 'commands' as Tab, label: 'Commands', icon: TerminalSquare, perm: 'MODS_VIEW' },
    { id: 'settings' as Tab, label: 'Settings', icon: Settings2, perm: 'MODS_VIEW' },
    { id: 'pals' as Tab, label: 'Pals', icon: Puzzle, perm: 'MODS_VIEW' },
    { id: 'logs' as Tab, label: 'Logs', icon: ScrollText, perm: 'CONSOLE_VIEW' },
  ].filter((t) => $activePermissions.includes(t.perm)));

  $effect(() => {
    if (!tabs.some((t) => t.id === tab)) tab = 'overview';
  });
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">PalDefender{#if $activeInstance} <span class="text-deep-400 text-sm">· {$activeInstance.name}</span>{/if}</h1>
      <div class="accent-divider mt-2 w-32"></div>
      {#if overview}
        <p class="text-[11px] text-deep-400 mt-1 flex flex-wrap items-center gap-x-3 gap-y-1">
          <span class="flex items-center gap-1.5"><span class="status-dot {$serverStatus.status}"></span>{$serverStatus.status}</span>
          <span class="font-mono">v{overview.version ?? '?'}</span>
          <span class={overview.loadable ? 'text-teal-300' : 'text-red-300'}>{overview.loadable ? 'installed and loadable' : 'installed, will not load'}</span>
          {#if overview.proxy_dll}<span class="font-mono">proxy {overview.proxy_dll}.dll</span>{/if}
        </p>
      {/if}
    </div>
    <button onclick={load} class="btn-secondary text-xs flex items-center gap-1.5"><RefreshCw size={12} /> Refresh</button>
  </div>

  {#if loading && !overview && !missing}
    <div class="card h-40 animate-pulse"></div>
  {:else if missing}
    <div class="card text-center py-12 text-deep-400 text-xs max-w-xl mx-auto">
      <FileJson size={26} class="mx-auto mb-3 opacity-50" />
      <p class="text-sm text-strong font-semibold mb-1">PalDefender is not installed on this server</p>
      <p class="leading-relaxed">
        Everything on this page works only when the mod is in the server files. Put <code class="font-mono text-pal-300">PalDefender.dll</code> and its proxy
        DLL (<code class="font-mono text-pal-300">d3d9.dll</code> or <code class="font-mono text-pal-300">version.dll</code>) into
        <code class="font-mono text-pal-300">Pal/Binaries/Win64</code> — upload the release zip on the
        <a href="/mods" class="underline text-pal-400 hover:text-pal-300">Mods</a> page or copy it in through
        <a href="/files" class="underline text-pal-400 hover:text-pal-300">Files</a> — then start the server once.
      </p>
    </div>
  {:else if error}
    <div class="card border-l-4 border-red-500 text-xs text-red-200">{error}</div>
  {:else if overview}
    <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px" role="tablist">
      {#each tabs as t (t.id)}
        <button role="tab" aria-selected={tab === t.id} onclick={() => (tab = t.id)}
                class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t flex items-center gap-1.5
                       {tab === t.id ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
          <t.icon size={12} /> {t.label}
        </button>
      {/each}
    </div>

    {#if tab === 'overview'}
      <OverviewTab overview={overview} />
    {:else if tab === 'rest'}
      <RestApiTab onchanged={load} />
    {:else if tab === 'players'}
      <PlayersTab />
    {:else if tab === 'moderation'}
      <ModerationTab />
    {:else if tab === 'commands'}
      <CommandsTab />
    {:else if tab === 'settings'}
      <SettingsTab />
    {:else if tab === 'pals'}
      <PalsTab />
    {:else if tab === 'logs'}
      <LogsTab restapiExists={overview.logs.restapi} />
    {/if}
  {/if}
</div>
