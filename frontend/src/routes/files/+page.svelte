<script lang="ts">
  /**
   * Files: the server folder in an explorer, and the settings files the
   * server reads when it starts. Each is a tab with its own URL (`/files`,
   * `/files?tab=settings`; the settings editors are a second row,
   * `&editor=raw`). Only a tab the account may see on this instance is offered.
   */
  import FileExplorer from '$lib/components/files/FileExplorer.svelte';
  import WorldSettingsPanel from '$lib/components/worldsettings/WorldSettingsPanel.svelte';
  import LegacyRedirect from '$components/layout/LegacyRedirect.svelte';
  import { page } from '$app/state';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { tabId, urlTab } from '$lib/urlTabs';
  import { FolderTree, Info, FileText, FileCode } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import type { TabItem } from '$components/ui/types';

  type Tab = 'files' | 'settings';

  const canFiles = $derived($activePermissions.includes('FILES_VIEW'));
  const canSettings = $derived($activePermissions.includes('PROPERTIES_VIEW'));
  const tabs = $derived<TabItem<Tab>[]>([
    ...(canFiles ? [{ id: 'files' as const, label: 'Files', icon: FileText }] : []),
    ...(canSettings ? [{ id: 'settings' as const, label: 'World Settings', icon: FileCode }] : []),
  ]);
  const tab = $derived(tabId(page.url, tabs));
  // `/files?tab=mods` was the address of a Mods tab here before Mods got its
  // own page; the tab parameter belongs to this route, so it is answered here.
  const movedToMods = $derived(urlTab(page.url) === 'mods');

  const canWrite = $derived($activePermissions.includes('FILES_WRITE'));
  // The explorer shows one tree: the server folder, laid out exactly like a
  // bare-metal Palworld dedicated server (PalServer/). These are the places
  // in it that matter for settings, saves and mods.
  const layout: Array<{ dir: string; note: string }> = [
    { dir: 'Pal/Saved/Config/WindowsServer/', note: 'PalWorldSettings.ini, Engine.ini, GameUserSettings.ini' },
    { dir: 'Pal/Saved/SaveGames/0/<world>/', note: 'one folder per world: Level.sav, LevelMeta.sav, Players/, backup/' },
    { dir: 'Pal/Binaries/Win64/', note: 'server executable, UE4SS core (dwmapi.dll, UE4SS.dll, UE4SS-settings.ini, UE4SS.log)' },
    { dir: 'Pal/Binaries/Win64/Mods/', note: 'UE4SS Lua mods (<Mod>/Scripts/main.lua) + mods.txt' },
    { dir: 'Pal/Binaries/Win64/ (native mods)', note: 'proxy-DLL mods sit loose here, e.g. PalDefender: d3d9.dll, PalDefender.dll, PalDefender/ (config, logs)' },
    { dir: 'Pal/Content/Paks/~mods/', note: '.pak asset mods (keep each .pak with its .ucas/.utoc)' },
    { dir: 'Pal/Content/Paks/LogicMods/', note: 'UE4SS Blueprint mods (.pak, loaded by BPModLoaderMod)' },
    { dir: 'steamapps/', note: 'Steam install manifest (build id)' },
  ];
</script>

<div class="page">
  {#if movedToMods}
    <LegacyRedirect to="/mods" keep={['kind']} />
  {:else}
    <PageHeader title="Files" subtitle={$activeInstanceId ? 'The server folder exactly as the game sees it, and the settings it reads at startup' : ''} />

    {#if tabs.length === 0}
      <EmptyState icon={FolderTree} title="Nothing to show here">
        <p>You need <code>FILES_VIEW</code> or <code>PROPERTIES_VIEW</code> on this instance.</p>
      </EmptyState>
    {:else}
      <Tabs {tabs} param="tab" label="Files views" />

      {#if tab === 'settings'}
        <WorldSettingsPanel />
      {:else if !$activeInstanceId}
        <EmptyState icon={FolderTree} title="No instances yet">
          <p>Create one on the Instances page, then browse its files here.</p>
        </EmptyState>
      {:else}
        <details class="card p-3! text-xs">
          <summary class="cursor-pointer flex items-center gap-2 text-surface-300 hover:text-surface-100 select-none">
            <Info size={14} class="text-primary-400" /> Where things live in the server folder
          </summary>
          <div class="mt-2 overflow-x-auto">
            <table class="data-table text-xs">
              <thead>
                <tr>
                  <th>Folder</th>
                  <th>Contains</th>
                </tr>
              </thead>
              <tbody>
                {#each layout as row (row.dir)}
                  <tr>
                    <td class="font-mono text-primary-300">{row.dir}</td>
                    <td class="text-surface-200">{row.note}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
            <p class="text-[10px] text-surface-500 mt-2">
              This is /palworld in the game container: one tree, exactly like a bare-metal PalServer folder. The server reads it at startup, so edits take effect on the next start.
              UE4SS is installed flat into Win64 (its Lua mods in Win64/Mods rather than Win64/ue4ss/Mods) because the nested layout crashes the server under Wine.
              Mods have their own page; backups, restarts and updates live under Maintenance.
            </p>
          </div>
        </details>

        <FileExplorer
          instanceId={$activeInstanceId}
          {canWrite}
          serverRunning={$isServerRunning}
        />
      {/if}
    {/if}
  {/if}
</div>
