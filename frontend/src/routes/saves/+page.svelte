<script lang="ts">
  /**
   * Save worlds under Pal/Saved/SaveGames/0/<world-id>/ with sizes, parsed
   * character facts, and the WorldOption.sav override warning. Includes a
   * zip import that auto-detects the world GUID.
   */
  import { api } from '$lib/api/client';
  import { userPermissions } from '$stores/auth';
  import { activeInstance } from '$stores/instances';
  import { addToast } from '$stores/toast';
  import type { SaveWorld } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { Globe, TriangleAlert, Users, RefreshCw, FileUp } from '@lucide/svelte';

  let worlds = $state<SaveWorld[]>([]);
  let active = $state<string | null>(null);
  let loading = $state(true);
  let importing = $state(false);
  let fileInput = $state<HTMLInputElement | undefined>(undefined);

  const canView = $derived($userPermissions.includes('SERVER_VIEW'));
  const canImport = $derived($userPermissions.includes('FILES_WRITE'));

  let epoch = 0;
  $effect(() => {
    $activeInstance?.id;
    const mine = ++epoch;
    loading = true;
    void load(mine);
  });

  async function load(mine: number) {
    try {
      const r = await api.getSaves();
      if (mine !== epoch) return;
      worlds = r.worlds;
      active = r.active;
    } catch { /* instance might not be reachable yet */ }
    finally { if (mine === epoch) loading = false; }
  }

  async function importSave() {
    const file = fileInput?.files?.[0];
    if (!file) return;
    importing = true;
    try {
      const r = await api.importWorld(file);
      addToast(
        `Imported world ${r.guid} — ${r.world_files} file(s), Level.sav ${formatBytes(r.level_sav_bytes)}${r.installed_config ? ', config installed' : ''}`,
        'success',
      );
      if (fileInput) fileInput.value = '';
      await load(epoch);
    } catch (e) {
      addToast(`Import failed: ${(e as Error).message}`, 'error');
    } finally {
      importing = false;
    }
  }

  function when(unix: number): string {
    return new Date(unix * 1000).toLocaleString();
  }
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">Saves</h1>
      <div class="accent-divider mt-2 w-32"></div>
      <p class="text-[11px] text-deep-400 mt-1">
        Pal/Saved/SaveGames · active world: {active ?? 'server default'}
      </p>
    </div>
    <div class="flex items-center gap-2">
      {#if canImport}
        <input
          bind:this={fileInput}
          type="file"
          accept=".zip"
          class="hidden"
          onchange={importSave}
        />
        <button onclick={() => fileInput?.click()} disabled={importing} class="btn-secondary flex items-center gap-2 text-xs">
          <FileUp size={14} /> {importing ? 'Importing…' : 'Import world zip'}
        </button>
      {/if}
      <button onclick={() => load(epoch)} class="btn-ghost p-2" title="Refresh"><RefreshCw size={14} /></button>
    </div>
  </div>

  {#if canImport}
    <p class="text-[10px] text-deep-500">
      Import expects a zip containing SaveGames/0/&lt;GUID&gt;/… (Level.sav required); a
      GameUserSettings.ini in the zip sets which GUID boots. Same-GUID files are replaced.
    </p>
  {/if}

  {#if loading}
    <div class="card h-40 flex items-center justify-center text-deep-400 text-xs"><Globe size={16} class="mr-2" /> Loading…</div>
  {:else if worlds.length === 0}
    <div class="card text-center py-10 text-xs text-deep-400">
      <Globe size={20} class="mx-auto mb-2 text-deep-500" />
      No save worlds yet — they appear after the server creates its first world.
    </div>
  {:else}
    <div class="space-y-3">
      {#each worlds as w (w.id)}
        <div class="card !p-4">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="min-w-0">
              <p class="text-sm font-semibold text-strong flex items-center gap-2">
                {w.name ?? w.id}
                {#if active === w.id}<span class="badge-running !text-[9px] !py-0">active</span>{/if}
              </p>
              <p class="text-[10px] font-mono text-deep-400 truncate max-w-md" title={w.id}>{w.id}</p>
              <p class="text-[10px] text-deep-400 mt-1">
                {formatBytes(w.size_bytes)} · {w.player_files} player file(s) · modified {when(w.modified)}
              </p>
            </div>
            <div class="text-right">
              {#if w.backup_bytes}
                <p class="text-[10px] text-deep-400"><a href="/backups" class="underline hover:text-deep-200">Palworld’s own backups</a>: {formatBytes(w.backup_bytes)}</p>
              {/if}
              {#if w.has_world_option}
                <p class="text-[10px] text-yellow-300 flex items-center gap-1 justify-end mt-1">
                  <TriangleAlert size={11} /> WorldOption.sav overrides the INI
                </p>
              {/if}
            </div>
          </div>
          {#if w.players.length}
            <div class="mt-3 pt-3 border-t border-deep-700/20">
              <p class="text-[10px] uppercase tracking-wider text-deep-400 mb-1.5 flex items-center gap-1"><Users size={11} /> Characters</p>
              <div class="flex flex-wrap gap-1.5">
                {#each w.players as p (p.file)}
                  <span class="px-2 py-1 pal-slot text-xs">
                    {p.name ?? p.file.slice(0, 8)}{#if p.level != null}<span class="text-deep-400"> · lvl {p.level}</span>{/if}
                  </span>
                {/each}
              </div>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
