<script lang="ts">
  import FileExplorer from '$lib/components/files/FileExplorer.svelte';
  import { userPermissions } from '$stores/auth';
  import { activeInstanceId } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { FolderTree, Info } from '@lucide/svelte';

  const canWrite = $derived($userPermissions.includes('FILES_WRITE'));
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

<div class="space-y-4">
  <div>
    <h1 class="text-lg font-bold text-strong uppercase tracking-widest flex items-center gap-2">
      <FolderTree size={18} class="text-pal-400" /> Files
    </h1>
    <div class="accent-divider mt-2 w-28"></div>
  </div>

  <details class="card !p-3 text-xs">
    <summary class="cursor-pointer flex items-center gap-2 text-deep-300 hover:text-deep-100 select-none">
      <Info size={14} class="text-pal-400" /> Where things live in the server folder
    </summary>
    <div class="mt-2 overflow-x-auto">
      <table class="w-full text-[11px]">
        <thead>
          <tr class="text-deep-400 uppercase tracking-wider text-[10px] border-b border-deep-600/30">
            <th class="text-left py-1 pr-3 font-medium">Folder</th>
            <th class="text-left py-1 font-medium">Contains</th>
          </tr>
        </thead>
        <tbody>
          {#each layout as row (row.dir)}
            <tr class="border-b border-deep-700/20 last:border-0">
              <td class="py-1 pr-3 font-mono text-pal-300">{row.dir}</td>
              <td class="py-1 text-deep-400">{row.note}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="text-[10px] text-deep-500 mt-2">
        This is /palworld in the game container: one tree, exactly like a bare-metal PalServer folder. The server reads it at startup, so edits take effect on the next start.
        UE4SS is installed flat into Win64 (its Lua mods in Win64/Mods rather than Win64/ue4ss/Mods) because the nested layout crashes the server under Wine.
        Backups, logs and panel settings are managed on their own pages.
      </p>
    </div>
  </details>

  {#if !$activeInstanceId}
    <div class="card text-center py-10 text-deep-400 text-xs">
      <FolderTree size={24} class="mx-auto mb-3 opacity-50" />
      No instances yet — create one on the Instances page, then browse its files here.
    </div>
  {:else}
    <FileExplorer
      instanceId={$activeInstanceId}
      {canWrite}
      serverRunning={$isServerRunning}
    />
  {/if}
</div>
