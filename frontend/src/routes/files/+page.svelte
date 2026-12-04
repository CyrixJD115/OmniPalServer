<script lang="ts">
  import FileExplorer from '$lib/components/files/FileExplorer.svelte';
  import { userPermissions } from '$stores/auth';
  import { activeInstanceId } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { FolderTree, Info } from '@lucide/svelte';

  const canWrite = $derived($userPermissions.includes('FILES_WRITE'));
  // The explorer roots at the instance directory; these are the folders
  // that mean something to the game container (the rest is panel state).
  const layout: Array<{ dir: string; mounts: string; note: string }> = [
    { dir: 'server/', mounts: '/palworld/Pal/Saved', note: 'PalWorldSettings.ini, Engine.ini, SaveGames/<world>/, game logs' },
    { dir: 'mods/', mounts: '/palworld/Pal/Binaries/Win64/Mods', note: 'UE4SS script mods + mods.txt' },
    { dir: 'logicmods/', mounts: '/palworld/Pal/Content/Paks/LogicMods', note: 'UE4SS Blueprint mods (.pak)' },
    { dir: 'nativemods/', mounts: '/palworld/nativemods', note: 'native / proxy-DLL mods, synced into Win64 on boot' },
    { dir: 'steamapps/', mounts: '/palworld/steamapps', note: 'Steam install manifest (build id)' },
    { dir: 'backups/', mounts: '—', note: 'compressed archives the panel makes (.trash, .pre-restore)' },
    { dir: 'Game volume', mounts: '/palworld (whole game volume)', note: 'switch the explorer to “Game volume”: UE4SS core (UE4SS.dll, UE4SS-settings.ini), PalDefender/, d3d9.dll — everything at the Win64 level and above' },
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
      <Info size={14} class="text-pal-400" /> What lives in this instance directory
    </summary>
    <div class="mt-2 overflow-x-auto">
      <table class="w-full text-[11px]">
        <thead>
          <tr class="text-deep-400 uppercase tracking-wider text-[10px] border-b border-deep-600/30">
            <th class="text-left py-1 pr-3 font-medium">Folder</th>
            <th class="text-left py-1 pr-3 font-medium">In the game container</th>
            <th class="text-left py-1 font-medium">Contains</th>
          </tr>
        </thead>
        <tbody>
          {#each layout as row (row.dir)}
            <tr class="border-b border-deep-700/20 last:border-0">
              <td class="py-1 pr-3 font-mono text-pal-300">{row.dir}</td>
              <td class="py-1 pr-3 font-mono text-deep-300">{row.mounts}</td>
              <td class="py-1 text-deep-400">{row.note}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="text-[10px] text-deep-500 mt-2">
        Edits under server/, mods/, logicmods/, nativemods/ and the game volume need a server restart to take effect.
        Panel state (server_settings.yaml, whitelist.yaml, players.json, bans.yaml) is edited through its own pages, not here.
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
