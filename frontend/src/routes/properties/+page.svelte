<script lang="ts">
  /**
   * World settings: PalWorldSettings.ini as typed, grouped entries with
   * defaults, validation, warnings (WorldOption.sav override, REST pins),
   * and a raw editor. An Engine.ini tab covers tick-rate/netcode tuning.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { userPermissions } from '$stores/auth';
  import { activeInstanceId } from '$stores/instances';
  import type { WorldSettingEntry, EngineEntry } from '$types/index';
  import { FileCode, Save, RefreshCw, TriangleAlert, Lock, Loader2 } from '@lucide/svelte';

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
  let loading = $state(true);
  let saving = $state<string | null>(null);
  let filter = $state('');
  let groupFilter = $state<'all' | WorldSettingEntry['group']>('all');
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
      dirtyValues = {};
    } catch (e: any) {
      if (mine === epoch) addToast(`Failed to load settings: ${e.message}`, 'error');
    } finally {
      if (mine === epoch) loading = false;
    }
  }

  const groups: Array<{ id: 'all' | WorldSettingEntry['group']; label: string }> = [
    { id: 'all', label: 'All' },
    { id: 'server', label: 'Server' },
    { id: 'access', label: 'Access' },
    { id: 'world', label: 'World' },
    { id: 'rates', label: 'Rates' },
    { id: 'players', label: 'Players' },
    { id: 'pvp', label: 'PvP' },
    { id: 'network', label: 'Network' },
  ];

  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return entries.filter(
      (e) =>
        (groupFilter === 'all' || e.group === groupFilter) &&
        (!q || e.key.toLowerCase().includes(q) || e.description.toLowerCase().includes(q)),
    );
  });
  const dirtyCount = $derived(Object.keys(dirtyValues).length);

  function isChanged(e: WorldSettingEntry): boolean {
    return e.key in dirtyValues;
  }

  async function saveKey(entry: WorldSettingEntry) {
    const value = dirtyValues[entry.key];
    if (value === undefined) return;
    saving = entry.key;
    try {
      const r = await api.saveWorldSetting(entry.key, value);
      addToast(r.message, 'success');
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

  // Typed rendering of one setting's editor by kind.
  function inputClass(e: WorldSettingEntry): string {
    return `input w-full text-xs py-1.5 font-mono ${isChanged(e) ? 'ring-1 ring-pal-400/70' : ''}`;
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
    <div class="card">
      <div class="flex flex-wrap items-center gap-2 mb-3">
        <input bind:value={filter} class="input w-64 text-xs py-1.5" placeholder="Filter settings…" />
        <select bind:value={groupFilter} class="input w-36 text-xs py-1.5" aria-label="Group">
          {#each groups as g (g.id)}<option value={g.id}>{g.label}</option>{/each}
        </select>
        <span class="flex-1"></span>
        {#if dirtyCount}<span class="text-[10px] text-yellow-300 uppercase tracking-wider">{dirtyCount} unsaved</span>{/if}
      </div>
      <div class="space-y-2">
        {#each shown as e (e.key)}
          <div class="flex flex-wrap items-center gap-2 p-2 pal-slot">
            <div class="min-w-0 flex-1 basis-64">
              <p class="text-xs font-mono text-strong flex items-center gap-1.5">
                {e.key}
                {#if e.managed}<Lock size={10} class="text-yellow-400" title="Managed by the panel (re-pinned at start)" />{/if}
                {#if isChanged(e)}<span class="text-[9px] text-yellow-300 uppercase">edited</span>{/if}
              </p>
              <p class="text-[10px] text-deep-400 truncate" title={e.description}>{e.description}</p>
            </div>
            <div class="flex items-center gap-2 min-w-0 basis-72">
              {#if e.kind === 'bool'}
                <button onclick={() => (dirtyValues[e.key] = !(e.value as boolean) || isChanged(e) ? !(dirtyValues[e.key] ?? e.value as boolean) : true)}
                        class="text-xs px-3 py-1.5 border {isChanged(e) ? 'border-pal-400/70 text-pal-300' : (e.value ? 'border-teal-500/40 text-teal-300' : 'border-deep-600/40 text-deep-300')}"
                        title="Click to toggle (True/False)">
                  {isChanged(e) ? (dirtyValues[e.key] ? 'True' : 'False') : ((e.value as boolean) ? 'True' : 'False')}
                </button>
              {:else if e.kind === 'enum' && e.choices}
                <select class={inputClass(e)} value={String(e.value)}
                        onchange={(ev) => (dirtyValues[e.key] = (ev.currentTarget as HTMLSelectElement).value)}>
                  {#each e.choices as c (c)}<option value={c}>{c}</option>{/each}
                </select>
              {:else if e.kind === 'list'}
                <input class={inputClass(e)} value={(e.value as string[]).join(',')}
                       onchange={(ev) => (dirtyValues[e.key] = (ev.currentTarget as HTMLInputElement).value.split(',').map((s) => s.trim()).filter(Boolean))} />
              {:else if e.kind === 'int'}
                <input type="number" class={inputClass(e)} value={Number(e.value)}
                       min={e.min ?? undefined} max={e.max ?? undefined}
                       oninput={(ev) => (dirtyValues[e.key] = Number((ev.currentTarget as HTMLInputElement).value))} />
              {:else if e.kind === 'float'}
                <input type="number" step="0.000001" class={inputClass(e)} value={Number(e.value)}
                       min={e.min ?? undefined} max={e.max ?? undefined}
                       oninput={(ev) => (dirtyValues[e.key] = Number((ev.currentTarget as HTMLInputElement).value))} />
              {:else}
                <input class={inputClass(e)} value={String(e.value)}
                       oninput={(ev) => (dirtyValues[e.key] = (ev.currentTarget as HTMLInputElement).value)} />
              {/if}
              <span class="text-[10px] text-deep-500 whitespace-nowrap">default {e.default || '—'}</span>
              {#if canEdit}
                <button onclick={() => saveKey(e)} disabled={!isChanged(e) || saving !== null}
                        class="btn-ghost p-1.5 text-teal-300 disabled:opacity-30" title="Save {e.key}">
                  {#if saving === e.key}<Loader2 size={13} class="animate-spin" />{:else}<Save size={13} />{/if}
                </button>
              {/if}
            </div>
          </div>
        {:else}
          <p class="text-deep-400 text-center py-6 text-xs">No settings match.</p>
        {/each}
      </div>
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
        {#if canEdit}
          <button onclick={saveEngineRaw} disabled={saving !== null || engineRawDraft === engineRawDraft && false}
                  hidden aria-hidden="true"></button>
        {/if}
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
          <button onclick={saveEngineRaw} disabled={saving !== null || engineRawDraft === rawDraft}
                  class="btn-primary text-xs px-4 py-1.5 mt-2 flex items-center gap-1.5 disabled:opacity-40">
            <Save size={13} /> {saving === 'engine' ? 'Saving…' : 'Save Engine.ini'}
          </button>
        {/if}
      </details>
    </div>
  {/if}
</div>
