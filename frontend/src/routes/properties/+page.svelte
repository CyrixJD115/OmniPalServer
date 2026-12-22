<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirtyCount > 0 || rawDirty || engineDirty);
  /**
   * World settings: PalWorldSettings.ini as friendly, grouped entries
   * (plain-English names, the right control per type, per-line reset to the
   * game's default, one "Save all"), warnings (WorldOption.sav override,
   * invalid values, REST pins) and a raw editor. An Engine.ini tab covers
   * tick-rate/netcode tuning.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import type { WorldSettingEntry, WorldSettingGroup, EngineEntry } from '$types/index';
  import { FileCode, Save, RefreshCw, Loader2, FileText, Cog } from '@lucide/svelte';
  import WorldSettingRow from '$lib/components/worldsettings/WorldSettingRow.svelte';
  import { GROUPS, groupLabel, filterEntries, sameValue, validate, differsFromDefault } from '$lib/worldsettings';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';
  import { uniqueKeys } from '$lib/keys';
  import Callout from '$components/ui/Callout.svelte';
  import SaveBar from '$components/ui/SaveBar.svelte';
  import type { TabItem } from '$components/ui/types';
  import { Search } from '@lucide/svelte';

  type Tab = 'world' | 'raw' | 'engine';
  const TABS: TabItem<Tab>[] = [
    { id: 'world', label: 'Typed', icon: FileCode },
    { id: 'raw', label: 'Raw INI', icon: FileText },
    { id: 'engine', label: 'Engine.ini', icon: Cog },
  ];
  // `/properties?tab=raw`
  const tab = $derived(tabId(page.url, TABS));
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
  let engineLoading = $state(true);
  let engineError = $state<string | null>(null);
  let saving = $state<string | null>(null);
  let filter = $state('');
  let groupFilter = $state<'all' | WorldSettingGroup>('all');
  let changedOnly = $state(false);
  let showKeys = $state(false);
  let dirtyValues = $state<Record<string, unknown>>({});

  const canEdit = $derived($activePermissions.includes('PROPERTIES_EDIT'));

  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    loading = true;
    entries = [];
    engineLoading = true;
    engineEntries = [];
    void load(mine);
    void loadEngine(mine);
  });

  async function load(mine: number) {
    try {
      const [ws, raw] = await Promise.all([api.getWorldSettings(), api.getWorldSettingsRaw()]);
      if (mine !== epoch) return;
      entries = ws.entries;
      warnings = ws.warnings;
      managedKeys = ws.managed_keys;
      activeWorld = ws.active_world_name ?? ws.active_world;
      running = ws.running;
      rawText = raw;
      rawDraft = raw;
      dirtyValues = {};
    } catch (e: any) {
      if (mine === epoch) addToast(`Failed to load settings: ${e.message}`, 'error');
    } finally {
      if (mine === epoch) loading = false;
    }
  }

  /**
   * Engine.ini loads on its own: neither file's failure hides the other, and
   * saving a tick rate leaves unsaved world settings alone.
   */
  async function loadEngine(mine: number) {
    try {
      const engine = await api.getEngine();
      if (mine !== epoch) return;
      engineEntries = engine.entries;
      // Keep a raw draft that is still being edited.
      if (engineRawDraft === engineRawText || engineLoading) engineRawDraft = engine.raw;
      engineRawText = engine.raw;
      running = engine.running;
      engineError = null;
    } catch (e: any) {
      if (mine === epoch) engineError = e.message.replace(/^API Error \d+: /, '');
    } finally {
      if (mine === epoch) engineLoading = false;
    }
  }

  const rawDirty = $derived(rawDraft !== rawText);
  const engineDirty = $derived(engineRawDraft !== engineRawText);
  const lockEngine = $derived(!canEdit || saving !== null || engineDirty);
  function refresh() {
    if ((dirtyCount || rawDirty || engineDirty) && !window.confirm('Discard unsaved settings and reload both files?')) return;
    const mine = ++epoch;
    loading = engineLoading = true;
    void load(mine);
    void loadEngine(mine);
  }

  // The file can repeat a key (`Paths=` in [Core.System]), so section + key
  // does not identify a row.
  const engineKeys = $derived(uniqueKeys(engineEntries, (e) => `${e.section}/${e.key}/${e.index ?? ''}`));

  async function saveEngineKey(e: EngineEntry, value: unknown) {
    saving = 'engine';
    try {
      const r = await api.saveEngineKey(e.section, e.key, e.index, value);
      addToast(r.restart_required ? `${e.key} saved. Restart the server to apply.` : `${e.key} saved`, 'success');
    } catch (err: any) {
      addToast(err.message.replace(/^API Error \d+: /, ''), 'error');
    }
    await loadEngine(epoch);
    saving = null;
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
    if (!dirtyCount || rawDirty || saving) return;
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
    if (dirtyCount || saving) return;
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
      engineRawText = engineRawDraft;
      await loadEngine(epoch);
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
    saving = null;
  }

</script>

<div class="page">
  <PageHeader title="World Settings" subtitle={`PalWorldSettings.ini${activeWorld ? ` · world ${activeWorld}` : ''} · changes apply at the next server start`}>
    {#snippet actions()}
      {#if running}<span class="chip chip-success">running — restart to apply</span>{/if}
      <button type="button" onclick={refresh} disabled={saving !== null || loading || engineLoading} class="btn btn-neutral btn-sm gap-2" title="Refresh"><RefreshCw size={13} /> Refresh</button>
    {/snippet}
  </PageHeader>

  {#if warnings.length}
    <Callout tone="warning">
      <ul class="list-disc space-y-1 pl-4">
        {#each warnings as w (w)}<li>{w}</li>{/each}
      </ul>
    </Callout>
  {/if}

  <Tabs tabs={TABS} param="tab" label="World settings views" />
  {#if tab === 'world' && rawDirty}
    <Callout tone="warning">Save or discard the Raw INI draft to edit individual settings.</Callout>
  {:else if tab === 'raw' && dirtyCount}
    <Callout tone="warning">Save or discard the changes in Typed to edit the raw file.</Callout>
  {:else if tab === 'engine' && engineDirty}
    <Callout tone="warning">Save or discard the Engine.ini draft to edit individual values.</Callout>
  {/if}

  {#if tab === 'engine' ? engineLoading : loading}
    <div class="card h-64 flex items-center justify-center text-muted text-xs"><Loader2 size={16} class="inline animate-spin" /> Loading…</div>
  {:else if tab === 'world'}
    <div class="space-y-3">
      <div class="card p-3! space-y-3">
        <div class="flex flex-wrap items-center gap-2">
          <div class="relative flex-1 min-w-[12rem]">
            <Search size={13} class="absolute left-2.5 top-1/2 -translate-y-1/2 text-surface-500 pointer-events-none" />
            <input bind:value={filter} class="input w-full text-xs py-1.5 pl-8" placeholder="Search settings…" aria-label="Search settings" />
          </div>
          <label class="flex items-center gap-1.5 text-xs text-surface-300 cursor-pointer">
            <input type="checkbox" bind:checked={changedOnly} class="accent-primary-500" />
            Changed only{changedCount ? ` (${changedCount})` : ''}
          </label>
          <label class="flex items-center gap-1.5 text-xs text-surface-300 cursor-pointer">
            <input type="checkbox" bind:checked={showKeys} class="accent-primary-500" />
            Show ini names
          </label>
        </div>
        <div class="flex gap-1.5 overflow-x-auto pb-1 -mx-1 px-1 sm:flex-wrap sm:overflow-visible sm:pb-0" role="tablist" aria-label="Sections">
          <button type="button" role="tab" aria-selected={groupFilter === 'all'} onclick={() => (groupFilter = 'all')} class="pill shrink-0">
            All
          </button>
          {#each GROUPS as g (g.id)}
            {#if groupCounts[g.id]}
              <button type="button" role="tab" aria-selected={groupFilter === g.id} onclick={() => (groupFilter = g.id)} class="pill shrink-0">
                {g.label}
              </button>
            {/if}
          {/each}
        </div>
      </div>

      {#if canEdit}
        <SaveBar count={dirtyCount} invalid={invalidCount} saving={saving !== null} onsave={saveAll} ondiscard={() => (dirtyValues = {})} />
      {/if}

      {#each sections as sec (sec.id)}
        <section class="space-y-2">
          {#if groupFilter === 'all'}
            <h2 class="text-[11px] font-bold uppercase tracking-widest text-surface-300 pt-2">{groupLabel(sec.id)}</h2>
          {/if}
          {#each sec.items as e (e.key)}
            <WorldSettingRow entry={e} edits={dirtyValues} canEdit={canEdit && !rawDirty && saving === null} {showKeys} onedit={edit} />
          {/each}
        </section>
      {:else}
        <p class="card text-muted text-center py-6 text-xs">
          {changedOnly ? 'Every setting is at its default.' : 'No settings match.'}
        </p>
      {/each}
      <p class="text-[10px] text-surface-500 px-1">
        Names, defaults and limits follow the game's own DefaultPalWorldSettings.ini and the official configuration
        docs (docs.palworldgame.com). Settings marked <span class="text-warning-300">perf</span> cost server performance
        when raised.
      </p>
    </div>
  {:else if tab === 'raw'}
    <div class="card space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="card-header mb-0!">PalWorldSettings.ini</h2>
        {#if canEdit}
          {#if rawDirty}<button class="btn btn-ghost btn-sm" disabled={!!saving} onclick={() => rawDraft = rawText}>Discard</button>{/if}
          <button onclick={saveRaw} disabled={saving !== null || rawDraft === rawText}
                  class="btn btn-primary flex items-center gap-1.5 disabled:opacity-40 btn-sm">
            <Save size={13} /> {saving === 'raw' ? 'Saving…' : 'Save'}
          </button>
        {/if}
      </div>
      <textarea bind:value={rawDraft} readonly={!canEdit || dirtyCount > 0 || saving !== null} rows="18" spellcheck="false"
                class="input w-full font-mono text-xs leading-relaxed"
                aria-label="PalWorldSettings.ini contents"></textarea>
      <p class="text-[10px] text-muted">
        The game parses this line as a whole: one malformed value reverts <b>every</b> setting to defaults, so the save is
        validated (and the REST pins re-checked) before it lands on disk.
      </p>
    </div>
  {:else}
    <div class="card space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="card-header mb-0!">Engine.ini — tick rate &amp; netcode</h2>
      </div>
      {#if engineError}
        <Callout tone="warning">Could not load Engine.ini: {engineError}</Callout>
      {/if}
      <div class="space-y-2">
        {#each engineEntries as e, i (engineKeys[i])}
          <div class="flex flex-wrap items-center gap-2 p-2 well">
            <div class="min-w-0 flex-1 basis-64">
              <p class="break-all text-xs font-mono text-surface-50">{e.key}</p>
              <p class="text-[10px] text-muted truncate" title={e.description}>{e.description}</p>
              <p class="text-[9px] text-surface-500 font-mono truncate">{e.section}</p>
            </div>
            <div class="flex min-w-0 max-w-full flex-wrap items-center gap-2">
              {#if e.kind === 'bool'}
                <button onclick={() => saveEngineKey(e, !(e.value as boolean))}
                        disabled={lockEngine}
                        class="text-xs px-3 py-1.5 border {(e.value as boolean) ? 'border-success-500/40 text-success-300' : 'border-surface-600/40 text-surface-300'}">
                  {(e.value as boolean) ? 'true' : 'false'}
                </button>
              {:else if e.kind === 'int'}
                <input type="number" class="input w-32 text-xs py-1.5 font-mono" value={Number(e.value)}
                       required min={e.min ?? undefined} max={e.max ?? undefined} disabled={lockEngine}
                       onchange={(ev) => {
                         const input = ev.currentTarget;
                         if (input.reportValidity()) void saveEngineKey(e, input.valueAsNumber);
                         else input.value = String(e.value);
                       }} />
              {:else}
                <input class="input w-64 max-w-full text-xs py-1.5 font-mono" value={String(e.value)} disabled={lockEngine}
                       onchange={(ev) => saveEngineKey(e, ev.currentTarget.value)} />
              {/if}
              {#if e.default !== null}<span class="break-all text-[10px] text-surface-500">default {e.default}</span>{/if}
            </div>
          </div>
        {/each}
      </div>
      <details>
        <summary class="text-xs text-muted cursor-pointer hover:text-surface-200">Raw Engine.ini</summary>
        <textarea bind:value={engineRawDraft} readonly={!canEdit || saving !== null} rows="12" spellcheck="false"
                  class="input w-full font-mono text-xs leading-relaxed mt-2" aria-label="Engine.ini contents"></textarea>
        {#if canEdit}
          {#if engineDirty}<button class="btn btn-ghost btn-sm" disabled={!!saving} onclick={() => engineRawDraft = engineRawText}>Discard</button>{/if}
          <button onclick={saveEngineRaw} disabled={saving !== null || engineRawDraft === engineRawText}
                  class="btn btn-primary mt-2 flex items-center gap-1.5 disabled:opacity-40 btn-sm">
            <Save size={13} /> {saving === 'engine' ? 'Saving…' : 'Save Engine.ini'}
          </button>
        {/if}
      </details>
    </div>
  {/if}
</div>
