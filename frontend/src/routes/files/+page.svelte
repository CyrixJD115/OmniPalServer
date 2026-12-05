<script lang="ts">
  import FileExplorer from '$lib/components/files/FileExplorer.svelte';
  import { userPermissions } from '$stores/auth';
  import { activeInstanceId } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { FolderTree, Info } from '@lucide/svelte';

  const canWrite = $derived($userPermissions.includes('FILES_WRITE'));
  // "Server files" is the whole of /palworld — the same tree a bare-metal
  // dedicated server has. These are the folders in it that matter most.
  const layout: Array<{ dir: string; note: string }> = [
    { dir: 'Pal/Saved/Config/WindowsServer/', note: 'PalWorldSettings.ini, Engine.ini' },
    { dir: 'Pal/Saved/SaveGames/', note: 'one folder per world (Level.sav, Players/, backup/)' },
    { dir: 'Pal/Binaries/Win64/', note: 'server executable, UE4SS core (UE4SS.dll, UE4SS-settings.ini), PalDefender/, d3d9.dll' },
    { dir: 'Pal/Binaries/Win64/Mods/', note: 'UE4SS script mods + mods.txt' },
    { dir: 'Pal/Content/Paks/LogicMods/', note: 'UE4SS Blueprint mods (.pak)' },
    { dir: 'nativemods/', note: 'native / proxy-DLL mods, synced into Win64 on boot' },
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
      <Info size={14} class="text-pal-400" /> What lives in the server files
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
        Server files are the whole of /palworld in the game container, one tree exactly like a bare-metal server. Edits there take effect on the next server start.
        Panel files hold the panel's own backups and logs; panel state (server_settings.yaml, whitelist.yaml, players.json, bans.yaml) is edited through its own pages.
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
