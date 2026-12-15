<script lang="ts">
  /**
   * Save worlds, a tab of the Maintenance page: the worlds under
   * Pal/Saved/SaveGames/0/<world-id>/ with sizes, parsed character facts, and
   * the WorldOption.sav override warning. Includes a zip import that
   * auto-detects the world GUID.
   */
  import { api } from '$lib/api/client';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { addToast } from '$stores/toast';
  import type { SaveWorld } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { Globe, TriangleAlert, Users, RefreshCw, FileUp } from '@lucide/svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  let worlds = $state<SaveWorld[]>([]);
  let active = $state<string | null>(null);
  let loading = $state(true);
  let importing = $state(false);
  let fileInput = $state<HTMLInputElement | undefined>(undefined);

  const canView = $derived($activePermissions.includes('SERVER_VIEW'));
  const canImport = $derived($activePermissions.includes('FILES_WRITE'));

  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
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

<div class="flex flex-col gap-4">
  <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
    <p class="text-muted text-xs">Pal/Saved/SaveGames · active world: {active ?? 'server default'}</p>
    <div class="flex shrink-0 flex-wrap items-center gap-2">
      {#if canImport}
        <input bind:this={fileInput} type="file" accept=".zip" class="hidden" onchange={importSave} />
        <button type="button" onclick={() => fileInput?.click()} disabled={importing} class="btn btn-neutral btn-sm gap-2">
          <FileUp size={13} /> {importing ? 'Importing…' : 'Import world zip'}
        </button>
      {/if}
      <button type="button" onclick={() => load(epoch)} class="btn btn-ghost btn-icon" title="Refresh"><RefreshCw size={14} /></button>
    </div>
  </div>

  {#if canImport}
    <p class="hint">
      Import expects a zip containing <code>SaveGames/0/&lt;GUID&gt;/…</code> (<code>Level.sav</code> required); a
      <code>GameUserSettings.ini</code> in the zip sets which GUID boots. Same-GUID files are replaced.
    </p>
  {/if}

  {#if loading}
    <div class="card h-40 animate-pulse"></div>
  {:else if worlds.length === 0}
    <EmptyState icon={Globe} title="No save worlds yet">
      <p>They appear after the server creates its first world.</p>
    </EmptyState>
  {:else}
    <div class="space-y-3">
      {#each worlds as w (w.id)}
        <div class="card p-4!">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="min-w-0">
              <p class="text-sm font-semibold text-surface-50 flex items-center gap-2">
                {w.name ?? w.id}
                {#if active === w.id}<span class="chip chip-success text-[9px]! py-0!">active</span>{/if}
              </p>
              <p class="text-[10px] font-mono text-muted truncate max-w-md" title={w.id}>{w.id}</p>
              <p class="text-[10px] text-muted mt-1">
                {formatBytes(w.size_bytes)} · {w.player_files} player file(s) · modified {when(w.modified)}
              </p>
            </div>
            <div class="text-right">
              {#if w.backup_bytes}
                <p class="text-[10px] text-muted"><a href="/maintenance" class="underline hover:text-surface-200">Palworld’s own backups</a>: {formatBytes(w.backup_bytes)}</p>
              {/if}
              {#if w.has_world_option}
                <p class="text-[10px] text-warning-300 flex items-center gap-1 justify-end mt-1">
                  <TriangleAlert size={11} /> WorldOption.sav overrides the INI
                </p>
              {/if}
            </div>
          </div>
          {#if w.players.length}
            <div class="mt-3 pt-3 border-t border-surface-700/20">
              <p class="text-[10px] uppercase tracking-wider text-muted mb-1.5 flex items-center gap-1"><Users size={11} /> Characters</p>
              <div class="flex flex-wrap gap-1.5">
                {#each w.players as p (p.file)}
                  <span class="px-2 py-1 well text-xs">
                    {p.name ?? p.file.slice(0, 8)}{#if p.level != null}<span class="text-muted"> · lvl {p.level}</span>{/if}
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
