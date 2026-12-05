<script lang="ts">
  /**
   * World settings: PalWorldSettings.ini as friendly, grouped entries
   * (plain-English names, the right control per type, per-line reset to the
   * game's default, one "Save all"), warnings (WorldOption.sav override,
   * invalid values, REST pins) and a raw editor. An Engine.ini tab covers
   * tick-rate/netcode tuning.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { userPermissions } from '$stores/auth';
  import { activeInstanceId } from '$stores/instances';
  import type { WorldSettingEntry, WorldSettingGroup, EngineEntry } from '$types/index';
  import { FileCode, Save, RefreshCw, TriangleAlert, Loader2, Undo2, Search } from '@lucide/svelte';
  import WorldSettingRow from '$lib/components/worldsettings/WorldSettingRow.svelte';
  import { GROUPS, groupLabel, filterEntries, sameValue, validate, differsFromDefault } from '$lib/worldsettings';

  type Tab = 'world' | 'raw' | 'engine';
  let tab = $state<Tab>('world');
  let entries = $state<WorldSettingEntry[]>([]);
  let warnings = $state<string[]>([]);
  let managedKeys = $state<string[]>([]);
  let activeWorld = $state<string | null>(null);
  let running = $state(false);
  let engineEntries = $state<EngineEntry[]>([]);
  let rawText = $state('');
  let rawDraft = $state('');
  let engineRawDraft = $state('');
  let engineRawText = $state('');
  let loading = $state(true);
  let saving = $state<string | null>(null);
  let filter = $state('');
  let groupFilter = $state<'all' | WorldSettingGroup>('all');
  let changedOnly = $state(false);
  let showKeys = $state(false);
  let dirtyValues = $state<Record<string, unknown>>({});

  const canEdit = $derived($userPermissions.includes('PROPERTIES_EDIT'));

  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    loading = true;
    entries = [];
    engineEntries = [];
    void load(mine);
  });

  async function load(mine: number) {
    try {
      const [ws, engine] = await Promise.all([api.getWorldSettings(), api.getEngine()]);
      if (mine !== epoch) return;
      entries = ws.entries;
      warnings = ws.warnings;
      managedKeys = ws.managed_keys;
      activeWorld = ws.active_world;
      running = ws.running;
      engineEntries = engine.entries;
      const raw = await api.getWorldSettingsRaw();
      rawText = raw;
      rawDraft = raw;
      engineRawDraft = engine.raw;
      engineRawText = engine.raw;
      dirtyValues = {};
    } catch (e: any) {
      if (mine === epoch) addToast(`Failed to load settings: ${e.message}`, 'error');
    } finally {
      if (mine === epoch) loading = false;
    }
  }

  const shown = $derived(
    filterEntries(entries, dirtyValues, { query: filter, group: groupFilter, changedOnly }),
  );
  /** Section headings only when every group is listed. */
  const sections = $derived.by(() => {
    if (groupFilter !== 'all') return [{ id: groupFilter, items: shown }];
    return GROUPS.map((g) => ({ id: g.id, items: shown.filter((e) => e.group === g.id) })).filter(
      (sec) => sec.items.length > 0,
    );
  });
  const groupCounts = $derived(
    Object.fromEntries(GROUPS.map((g) => [g.id, entries.filter((e) => e.group === g.id).length])),
  );
  const changedCount = $derived(entries.filter((e) => differsFromDefault(e, dirtyValues)).length);
  const dirtyCount = $derived(Object.keys(dirtyValues).length);
  const invalidCount = $derived(
    entries.filter((e) => e.key in dirtyValues && validate(e, dirtyValues[e.key])).length,
  );

  /** Record an edit; going back to the saved value drops it. */
  function edit(key: string, value: unknown) {
    const entry = entries.find((e) => e.key === key);
    if (!entry) return;
    const next = { ...dirtyValues };
    if (sameValue(value, entry.value)) delete next[key];
    else next[key] = value;
    dirtyValues = next;
  }

  async function saveAll() {
    if (!dirtyCount) return;
    if (invalidCount) {
      addToast(`Fix ${invalidCount} invalid value${invalidCount === 1 ? '' : 's'} first`, 'error');
      return;
    }
    saving = 'world';
    try {
      const r = await api.saveWorldSettings(dirtyValues);
      addToast(r.restart_required ? `${r.message}. Restart the server to apply.` : r.message, 'success');
      await load(epoch);
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
    saving = null;
  }

  async function saveRaw() {
    saving = 'raw';
    try {
      const r = await api.saveWorldSettingsRaw(rawDraft);
      addToast(r.message, 'success');
      for (const w of r.warnings ?? []) addToast(w, 'info', 8000);
      await load(epoch);
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
    saving = null;
  }

  async function saveEngineRaw() {
    saving = 'engine';
    try {
      const r = await api.saveEngineRaw(engineRawDraft);
      addToast(r.message, 'success');
      await load(epoch);
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
    saving = null;
  }

</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">World Settings</h1>
      <div class="accent-divider mt-2 w-48"></div>
      <p class="text-[11px] text-deep-400 mt-1">
        PalWorldSettings.ini{activeWorld ? ` · world ${activeWorld}` : ''} · changes apply at the next server start
      </p>
    </div>
    <div class="flex items-center gap-2">
      {#if running}<span class="badge-running !text-[9px] !py-0.5">running — restart to apply</span>{/if}
      <button onclick={() => load(epoch)} class="btn-ghost p-2" title="Refresh"><RefreshCw size={14} /></button>
    </div>
  </div>

  {#if warnings.length}
    <div class="card border-yellow-500/40 space-y-1">
      {#each warnings as w (w)}
        <p class="text-xs text-yellow-200 flex items-start gap-2"><TriangleAlert size={14} class="text-yellow-400 mt-0.5 shrink-0" /> {w}</p>
      {/each}
    </div>
  {/if}

  <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px" role="tablist">
    <button role="tab" aria-selected={tab === 'world'} onclick={() => (tab = 'world')}
            class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t flex items-center gap-1.5
                   {tab === 'world' ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
      <FileCode size={12} /> Typed
    </button>
    <button role="tab" aria-selected={tab === 'raw'} onclick={() => (tab = 'raw')}
            class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t
                   {tab === 'raw' ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
      Raw INI
    </button>
    <button role="tab" aria-selected={tab === 'engine'} onclick={() => (tab = 'engine')}
            class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t
                   {tab === 'engine' ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
      Engine.ini
    </button>
  </div>

  {#if loading}
    <div class="card h-64 flex items-center justify-center text-deep-400 text-xs"><Loader2 size={16} class="inline animate-spin" /> Loading…</div>
  {:else if tab === 'world'}
    <div class="space-y-3">
      <div class="card !p-3 space-y-3">
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative flex-1 min-w-[12rem]">
            <Search size={13} class="absolute left-2.5 top-1/2 -translate-y-1/2 text-deep-500 pointer-events-none" />
            <input bind:value={filter} class="input w-full text-xs py-1.5 pl-8" placeholder="Search settings…" aria-label="Search settings" />
          </div>
          <label class="flex items-center gap-1.5 text-xs text-deep-300 cursor-pointer">
            <input type="checkbox" bind:checked={changedOnly} class="accent-pal-500" />
            Changed only{changedCount ? ` (${changedCount})` : ''}
          </label>
          <label class="flex items-center gap-1.5 text-xs text-deep-300 cursor-pointer">
            <input type="checkbox" bind:checked={showKeys} class="accent-pal-500" />
            Show ini names
          </label>
        </div>
        <div class="flex gap-1.5 overflow-x-auto pb-1 -mx-1 px-1 sm:flex-wrap sm:overflow-visible sm:pb-0" role="tablist" aria-label="Sections">
          <button role="tab" aria-selected={groupFilter === 'all'} onclick={() => (groupFilter = 'all')}
                  class="shrink-0 text-[11px] px-2.5 py-1 border uppercase tracking-wider {groupFilter === 'all' ? 'border-pal-500/70 bg-pal-500/15 text-strong' : 'border-deep-600/50 text-deep-400 hover:text-deep-200'}">
            All
          </button>
          {#each GROUPS as g (g.id)}
            {#if groupCounts[g.id]}
              <button role="tab" aria-selected={groupFilter === g.id} onclick={() => (groupFilter = g.id)}
                      class="shrink-0 text-[11px] px-2.5 py-1 border uppercase tracking-wider {groupFilter === g.id ? 'border-pal-500/70 bg-pal-500/15 text-strong' : 'border-deep-600/50 text-deep-400 hover:text-deep-200'}">
                {g.label}
              </button>
            {/if}
          {/each}
        </div>
      </div>

      {#if dirtyCount && canEdit}
        <div class="sticky top-0 z-10 card !p-2.5 border-pal-500/50 flex flex-wrap items-center gap-2">
          <span class="text-xs text-strong">{dirtyCount} unsaved change{dirtyCount === 1 ? '' : 's'}</span>
          {#if invalidCount}<span class="text-xs text-red-400">· {invalidCount} invalid</span>{/if}
          <span class="flex-1"></span>
          <button onclick={() => (dirtyValues = {})} disabled={saving !== null}
                  class="btn-ghost text-xs px-3 py-1.5 flex items-center gap-1.5"><Undo2 size={13} /> Discard</button>
          <button onclick={saveAll} disabled={saving !== null || invalidCount > 0}
                  class="btn-primary text-xs px-4 py-1.5 flex items-center gap-1.5 disabled:opacity-40">
            {#if saving === 'world'}<Loader2 size={13} class="animate-spin" />{:else}<Save size={13} />{/if} Save all
          </button>
        </div>
      {/if}

      {#each sections as sec (sec.id)}
        <section class="space-y-2">
          {#if groupFilter === 'all'}
            <h2 class="text-[11px] font-bold uppercase tracking-widest text-deep-300 pt-2">{groupLabel(sec.id)}</h2>
          {/if}
          {#each sec.items as e (e.key)}
            <WorldSettingRow entry={e} edits={dirtyValues} {canEdit} {showKeys} onedit={edit} />
          {/each}
        </section>
      {:else}
        <p class="card text-deep-400 text-center py-6 text-xs">
          {changedOnly ? 'Every setting is at its default.' : 'No settings match.'}
        </p>
      {/each}
      <p class="text-[10px] text-deep-500 px-1">
        Names, defaults and limits follow the game's own DefaultPalWorldSettings.ini and the official configuration
        docs (docs.palworldgame.com). Settings marked <span class="text-amber-300">perf</span> cost server performance
        when raised.
      </p>
    </div>
  {:else if tab === 'raw'}
    <div class="card space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="card-header !mb-0">PalWorldSettings.ini</h2>
        {#if canEdit}
          <button onclick={saveRaw} disabled={saving !== null || rawDraft === rawText}
                  class="btn-primary text-xs px-4 py-1.5 flex items-center gap-1.5 disabled:opacity-40">
            <Save size={13} /> {saving === 'raw' ? 'Saving…' : 'Save'}
          </button>
        {/if}
      </div>
      <textarea bind:value={rawDraft} rows="18" spellcheck="false"
                class="input w-full font-mono text-xs leading-relaxed"
                aria-label="PalWorldSettings.ini contents"></textarea>
      <p class="text-[10px] text-deep-400">
        The game parses this line as a whole: one malformed value reverts <b>every</b> setting to defaults, so the save is
        validated (and the REST pins re-checked) before it lands on disk.
      </p>
    </div>
  {:else}
    <div class="card space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="card-header !mb-0">Engine.ini — tick rate &amp; netcode</h2>
      </div>
      <div class="space-y-2">
        {#each engineEntries as e (e.section + '/' + e.key)}
          <div class="flex flex-wrap items-center gap-2 p-2 pal-slot">
            <div class="min-w-0 flex-1 basis-64">
              <p class="text-xs font-mono text-strong">{e.key}</p>
              <p class="text-[10px] text-deep-400 truncate" title={e.description}>{e.description}</p>
              <p class="text-[9px] text-deep-500 font-mono truncate">{e.section}</p>
            </div>
            <div class="flex items-center gap-2">
              {#if e.kind === 'bool'}
                <button onclick={() => api.saveEngineKey(e.section, e.key, !(e.value as boolean)).then(() => load(epoch))}
                        disabled={!canEdit}
                        class="text-xs px-3 py-1.5 border {(e.value as boolean) ? 'border-teal-500/40 text-teal-300' : 'border-deep-600/40 text-deep-300'}">
                  {(e.value as boolean) ? 'true' : 'false'}
                </button>
              {:else if e.kind === 'int'}
                <input type="number" class="input w-32 text-xs py-1.5 font-mono" value={Number(e.value)}
                       min={e.min ?? undefined} max={e.max ?? undefined} disabled={!canEdit}
                       onchange={(ev) => api.saveEngineKey(e.section, e.key, Number((ev.currentTarget as HTMLInputElement).value)).then(() => load(epoch)).catch((err: any) => addToast(err.message, 'error'))} />
              {:else}
                <input class="input w-64 text-xs py-1.5 font-mono" value={String(e.value)} disabled={!canEdit}
                       onchange={(ev) => api.saveEngineKey(e.section, e.key, (ev.currentTarget as HTMLInputElement).value).then(() => load(epoch)).catch((err: any) => addToast(err.message, 'error'))} />
              {/if}
              {#if e.default !== null}<span class="text-[10px] text-deep-500">default {e.default}</span>{/if}
            </div>
          </div>
        {/each}
      </div>
      <details>
        <summary class="text-xs text-deep-400 cursor-pointer hover:text-deep-200">Raw Engine.ini</summary>
        <textarea bind:value={engineRawDraft} rows="12" spellcheck="false"
                  class="input w-full font-mono text-xs leading-relaxed mt-2" aria-label="Engine.ini contents"></textarea>
        {#if canEdit}
          <button onclick={saveEngineRaw} disabled={saving !== null || engineRawDraft === engineRawText}
                  class="btn-primary text-xs px-4 py-1.5 mt-2 flex items-center gap-1.5 disabled:opacity-40">
            <Save size={13} /> {saving === 'engine' ? 'Saving…' : 'Save Engine.ini'}
          </button>
        {/if}
      </details>
    </div>
  {/if}
</div>
