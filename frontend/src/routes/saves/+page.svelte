<script lang="ts">
  /**
   * Save worlds under Pal/Saved/SaveGames/0/<world-id>/ with sizes, parsed
   * character facts, and the WorldOption.sav override warning. Worlds get
   * friendly names here, and this is where the server is switched to another
   * or a new one. A zip import adds a world without switching to it.
   */
  import { api } from '$lib/api/client';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { addToast } from '$stores/toast';
  import type { SaveWorld } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { worldName } from '$lib/worlds';
  import { ArrowLeftRight, Check, Globe, Pencil, Plus, TriangleAlert, Users, RefreshCw, FileUp, X } from '@lucide/svelte';
  import ConfirmDialog from '$components/ui/ConfirmDialog.svelte';
  import WorldDialog from '$components/saves/WorldDialog.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  let worlds = $state<SaveWorld[]>([]);
  let active = $state<string | null>(null);
  let loading = $state(true);
  let importing = $state(false);
  let fileInput = $state<HTMLInputElement | undefined>(undefined);

  let target = $state<SaveWorld | 'new' | null>(null);
  let editing = $state<string | null>(null);
  let draft = $state('');
  let renaming = $state(false);
  /** An upload whose id is taken, waiting for a yes to replace that world. */
  let replace = $state<{ file: File; name: string } | null>(null);

  const canImport = $derived($activePermissions.includes('FILES_WRITE'));
  const canSwitch = $derived(canImport && $activePermissions.includes('SERVER_MANAGE'));
  const activeWorld = $derived(worlds.find((w) => w.id === active) ?? null);
  const activeName = $derived(activeWorld ? worldName(activeWorld) : active);

  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    loading = true;
    target = null;
    editing = null;
    replace = null;
    void load(mine);
  });

  async function load(mine: number) {
    try {
      const r = await api.getSaves();
      if (mine !== epoch) return;
      worlds = r.worlds;
      active = r.active;
    } catch (e) {
      if (mine === epoch) addToast(`Could not load the worlds: ${(e as Error).message}`, 'error');
    }
    finally { if (mine === epoch) loading = false; }
  }

  function pickFile() {
    const file = fileInput?.files?.[0];
    if (fileInput) fileInput.value = '';
    if (file) void importSave(file);
  }

  async function importSave(file: File, overwrite = false) {
    const mine = epoch;
    replace = null;
    importing = true;
    try {
      const r = await api.importWorld(file, overwrite);
      if (r.exists) {
        if (mine === epoch) replace = { file, name: r.label ? `${r.label} (${r.guid})` : r.guid };
      } else {
        addToast(r.message, 'success');
        await load(epoch);
      }
    } catch (e) {
      addToast(`Import failed: ${(e as Error).message}`, 'error');
    } finally {
      importing = false;
    }
  }

  function edit(w: SaveWorld) {
    editing = w.id;
    draft = w.label ?? '';
  }

  async function saveName(id: string) {
    renaming = true;
    try {
      await api.renameWorld(id, draft);
      editing = null;
      await load(epoch);
    } catch (e) {
      addToast((e as Error).message.replace(/^API Error \d+: /, ''), 'error');
    }
    renaming = false;
  }

  function switched(message: string) {
    target = null;
    addToast(message, 'success');
    void load(epoch);
  }

  function when(unix: number): string {
    return new Date(unix * 1000).toLocaleString();
  }
</script>

<div class="page">
  <PageHeader title="Saves" subtitle={`Pal/Saved/SaveGames · active world: ${activeName ?? 'server default'}`}>
    {#snippet actions()}
      {#if canImport}
        <input bind:this={fileInput} type="file" accept=".zip" class="hidden" onchange={pickFile} />
        <button type="button" onclick={() => fileInput?.click()} disabled={importing} class="btn btn-neutral btn-sm gap-2">
          <FileUp size={13} /> {importing ? 'Importing…' : 'Import world zip'}
        </button>
      {/if}
      {#if canSwitch}
        <button type="button" onclick={() => (target = 'new')} class="btn btn-primary btn-sm gap-2"><Plus size={13} /> New world</button>
      {/if}
      <button type="button" onclick={() => load(epoch)} class="btn btn-ghost btn-icon" title="Refresh"><RefreshCw size={14} /></button>
    {/snippet}
  </PageHeader>

  {#if canImport}
    <p class="hint">
      Import expects a zip containing <code>SaveGames/0/&lt;GUID&gt;/…</code> (<code>Level.sav</code> required). The world
      is added to the list; the server keeps its current one until you switch.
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
      {#each worlds as w (`${w.group}/${w.id}`)}
        <div class="card p-4!">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="min-w-0">
              {#if editing === w.id}
                <form class="flex items-center gap-1.5" onsubmit={(e) => { e.preventDefault(); void saveName(w.id); }}>
                  <!-- svelte-ignore a11y_autofocus -->
                  <input class="input text-sm py-1 w-64 max-w-full" bind:value={draft} maxlength="60" autofocus autocomplete="off"
                         placeholder={w.name ?? 'World name'} aria-label="World name" disabled={renaming}
                         onkeydown={(e) => { if (e.key === 'Escape') editing = null; }} />
                  <button type="submit" class="btn btn-ghost btn-icon" title="Save name" disabled={renaming}><Check size={14} /></button>
                  <button type="button" class="btn btn-ghost btn-icon" title="Cancel" onclick={() => (editing = null)}><X size={14} /></button>
                </form>
              {:else}
                <p class="text-sm font-semibold text-surface-50 flex items-center gap-2">
                  <span class="truncate">{worldName(w)}</span>
                  {#if active === w.id}<span class="chip chip-success text-[9px]! py-0!">active</span>{/if}
                  {#if canImport && w.group === '0'}
                    <button type="button" class="btn btn-ghost btn-icon" onclick={() => edit(w)} title="Rename" aria-label={`Rename ${worldName(w)}`}><Pencil size={12} /></button>
                  {/if}
                </p>
              {/if}
              <p class="text-[10px] font-mono text-muted truncate max-w-md" title={w.id}>{w.id}</p>
              <p class="text-[10px] text-muted mt-1">
                {#if w.waiting}
                  New. The game creates it when the server starts.
                {:else}
                  {formatBytes(w.size_bytes)} · {w.player_files} player file(s) · modified {when(w.modified)}
                {/if}
              </p>
            </div>
            <div class="text-right">
              {#if canSwitch && active !== w.id && w.group === '0'}
                <button type="button" class="btn btn-neutral btn-sm gap-2 mb-1" onclick={() => (target = w)}><ArrowLeftRight size={13} /> Switch</button>
              {/if}
              {#if w.backup_bytes}
                <p class="text-[10px] text-muted"><a href="/backups" class="underline hover:text-surface-200">Palworld’s own backups</a>: {formatBytes(w.backup_bytes)}</p>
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

<WorldDialog {target} current={activeName} ondone={switched} oncancel={() => (target = null)} />
<ConfirmDialog open={replace !== null} title="Replace this world?" confirmText="Replace"
  message={`The world ${replace?.name ?? ''} is already on this server. The uploaded one takes its place, and a copy of the old one is kept in Backups, under Archives.`}
  onconfirm={() => { if (replace) void importSave(replace.file, true); }} oncancel={() => (replace = null)} />
