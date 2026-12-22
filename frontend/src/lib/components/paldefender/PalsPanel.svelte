<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirty);
  /**
   * PalDefender's Pal files — templates, summons and import rules — with
   * the two REST calls that use them: hand a template to a player, or
   * summon one at map coordinates.
   */
  import { fmtBytes, pd, type PalsFile, type PalsKind } from '$lib/paldefender/api';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { uniqueKeys } from '$lib/keys';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import JsonView from './JsonView.svelte';
  import { FileJson, Plus, Save, Sparkles, Trash2, Upload, FileWarning, Sparkles as SparkleIcon } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import Field from '$components/ui/Field.svelte';

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  const KINDS: { id: PalsKind; label: string; dir: string }[] = [
    { id: 'template', label: 'Templates', dir: 'Pals/Templates' },
    { id: 'summon', label: 'Summons', dir: 'Pals/Summons' },
    { id: 'rule', label: 'Import rules', dir: 'Pals/ImportRules' },
  ];

  let kind = $state<PalsKind>('template');
  let files = $state<Record<PalsKind, PalsFile[]>>({ template: [], summon: [], rule: [] });
  let open = $state<string | null>(null);
  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
  let edit = $state<{ create: boolean; name: string; content: string; original: string } | null>(null);
  const dirty = $derived(!!edit && (edit.original !== edit.content || (edit.create && !!edit.name)));
  let deleting = $state<string | null>(null);
  let busy = $state(false);

  // "Use it" forms.
  import IdPicker from './IdPicker.svelte';
  let player = $state('');
  let give = $state<string[]>([]);
  let summonSource = $state('template');
  let summonTemplate = $state('');
  let summonPal = $state('');
  let at = $state({ x: '', y: '', z: '' });
  let level = $state('1');
  let flags = $state({ uncapturable: false, disableAI: false });
  let summoned = $state<Record<string, unknown> | null>(null);

  // Bumped on every instance switch. A load stores its answer only while
  // it belongs to the current pass, so a list from the previous instance
  // never lands on the new one.
  let pass = 0;
  const requests = { template: 0, summon: 0, rule: 0 };
  async function load(which: PalsKind, mine = pass) {
    const request = ++requests[which];
    try {
      const r = await pd.pals(which);
      if (mine === pass && request === requests[which]) files = { ...files, [which]: r.files };
    } catch (e: any) {
      addToast(`Could not list ${which} files: ${e.message}`, 'error');
    }
  }
  $effect(() => {
    $activeInstanceId;
    // One pass for all three kinds. Each answer is checked against that
    // same pass: with a counter of its own per call, the first two answers
    // read as stale and only the kind that happened to load last showed.
    const mine = ++pass;
    for (const k of KINDS) void load(k.id, mine);
  });

  function startEdit(file?: PalsFile) {
    if (!closeEditor()) return;
    const content = file ? JSON.stringify(file.json, null, 2) : '{\n}\n';
    edit = { create: !file, name: file?.name ?? '', content, original: content };
  }

  function closeEditor() {
    if (busy || (dirty && !window.confirm('Discard unsaved changes to this Pal file?'))) return false;
    edit = null;
    return true;
  }

  async function save() {
    if (!edit || busy || !edit.name.trim()) return;
    const name = edit.name.trim().replace(/\.json$/i, '');
    if (edit.create && files[kind].some(f => f.name.toLowerCase() === name.toLowerCase())) {
      addToast('A file with this name exists. Open it to edit or choose a new name.', 'error');
      return;
    }
    try {
      JSON.parse(edit.content);
    } catch (e: any) {
      addToast(`Not valid JSON: ${e.message}`, 'error');
      return;
    }
    busy = true;
    try {
      const r = await pd.savePal(kind, edit.name.trim(), edit.content);
      addToast(r.message, 'success');
      edit = null;
      await load(kind);
    } catch (e: any) {
      addToast(`Save failed: ${e.message}`, 'error');
    }
    busy = false;
  }

  async function remove(name: string) {
    deleting = null;
    busy = true;
    try {
      addToast((await pd.deletePal(kind, name)).message, 'success');
      open = null;
      if (kind === 'template') {
        give = give.filter(n => n !== name);
        if (summonTemplate === name) summonTemplate = '';
      }
      await load(kind);
    } catch (e: any) {
      addToast(`Delete failed: ${e.message}`, 'error');
    } finally { busy = false; }
  }

  function toggleGive(name: string) {
    give = give.includes(name) ? give.filter((n) => n !== name) : [...give, name];
  }

  async function doGive() {
    busy = true;
    try {
      await pd.call('POST', `give/paltemplate/${encodeURIComponent(player.trim())}`, {
        PalTemplates: give.map((n) => `${n}.json`),
      });
      addToast(`Gave ${give.length} template${give.length === 1 ? '' : 's'} to ${player.trim()}`, 'success');
    } catch (e: any) {
      addToast(e.message, 'error', 8000);
    }
    busy = false;
  }

  const validPosition = $derived(Object.values(at).every(v =>
    v != null && String(v).trim() !== '' && Number.isFinite(Number(v))));
  const validLevel = $derived(Number.isInteger(Number(level)) && Number(level) >= 1 && Number(level) <= 255);

  async function doSummon() {
    const [x, y, z] = [Number(at.x), Number(at.y), Number(at.z)];
    if (!validPosition) {
      addToast('X, Y and Z must be numbers', 'error');
      return;
    }
    busy = true;
    try {
      // Exactly one of PalID or PalTemplate; coordinates come from /getpos.
      const body = summonSource === 'template'
        ? { PalTemplate: `${summonTemplate}.json`, X: x, Y: y, Z: z, Uncapturable: flags.uncapturable, DisableAI: flags.disableAI }
        : { PalID: summonPal.trim(), X: x, Y: y, Z: z, Level: Number(level), Uncapturable: flags.uncapturable, DisableAI: flags.disableAI };
      const result = await pd.call<Record<string, unknown>>('POST', 'summon/pal', body);
      addToast('Summoned', 'success');
      open = null;
      await load('summon');
      summoned = result;
    } catch (e: any) {
      addToast(e.message, 'error', 8000);
    }
    busy = false;
  }

  // File stems are the row keys; two files can differ only in their
  // extension's case, which gives them one stem between them.
  function byKey(list: PalsFile[]) {
    const keys = uniqueKeys(list, (f) => f.name);
    return list.map((file, i) => ({ file, key: keys[i] }));
  }
  const list = $derived(byKey(files[kind]));
  const templateRows = $derived(byKey(files.template));
  const giveable = $derived(templateRows.filter((row) => !row.file.example && !!row.file.json));
  const idle = $derived(!$isServerRunning ? 'Start the server first.' : !$overview?.rest.enabled ? 'Enable the PalDefender REST API first.' : '');
</script>


<div class="grid grid-cols-1 gap-4 xl:grid-cols-3">
  <div class="space-y-4 xl:col-span-2">
    <div class="card space-y-4">
      <div class="flex flex-wrap items-center gap-3">
        <h2 class="card-header mb-0! flex items-center gap-2"><FileJson size={14} class="text-secondary-300" /> Pal files</h2>
        <div class="pill-group" role="tablist" aria-label="Pal file kind">
          {#each KINDS as k (k.id)}
            <button type="button" role="tab" aria-selected={kind === k.id} disabled={busy} onclick={() => { if (kind !== k.id && closeEditor()) { kind = k.id; open = null; } }}>
              {k.label} <span class="font-mono opacity-70">{files[k.id].length}</span>
            </button>
          {/each}
        </div>
        <span class="flex-1"></span>
        <span class="hint font-mono">PalDefender/{KINDS.find((k) => k.id === kind)?.dir}</span>
        {#if canManage}
          <button type="button" onclick={() => startEdit()} class="btn btn-primary btn-sm gap-2"><Plus size={13} /> New</button>
        {/if}
      </div>
      {#if list.length === 0}
        <EmptyState icon={FileJson} compact title={`No ${kind} files.`}>
          <p>PalDefender creates its example files the first time the server starts with it.</p>
        </EmptyState>
      {:else}
        <div class="border-surface-700/50 divide-surface-700/50 divide-y rounded border">
          {#each list as { file: f, key } (key)}
            <div>
              <button type="button" class="hover:bg-surface-800/40 flex w-full items-center gap-3 p-2.5 text-left text-sm transition-colors" onclick={() => (open = open === f.name ? null : f.name)} aria-expanded={open === f.name}>
                <span class="min-w-0 flex-1">
                  <span class="text-surface-50 font-medium">{f.name}{#if f.example}<span class="chip chip-neutral ml-2">example</span>{/if}</span>
                  {#if f.json === null}<span class="text-error-300 ml-2 text-xs">not a JSON object</span>{/if}
                </span>
                <span class="text-muted font-mono text-xs">{fmtBytes(f.size)} · {new Date(f.modified * 1000).toLocaleString()}</span>
              </button>
              {#if open === f.name}
                <div class="space-y-2 px-2.5 pb-3">
                  <JsonView value={f.json ?? 'unreadable'} />
                  {#if canManage}
                    <div class="flex gap-2">
                      <button type="button" disabled={busy || !f.json} onclick={() => startEdit(f)} class="btn btn-outline btn-sm">Edit</button>
                      <button type="button" disabled={busy || edit?.name === f.name} onclick={() => (deleting = f.name)} class="btn btn-ghost btn-sm text-error-300 gap-1.5"><Trash2 size={12} /> Delete</button>
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>

    {#if edit}
      <div class="card space-y-4">
        <h2 class="card-header mb-0!">{!edit.create ? `Edit ${edit.name}` : `New ${kind} file`}</h2>
        {#if edit.create}
          <Field label="Name" hint="Without the .json extension.">
            <input type="text" bind:value={edit.name} disabled={busy} class="input font-mono" spellcheck="false" placeholder="my_anubis" />
          </Field>
        {/if}
        <Field label="JSON" group>
          <textarea bind:value={edit.content} disabled={busy} rows="12" class="code-pane h-72 resize-y" spellcheck="false" aria-label="JSON content"></textarea>
        </Field>
        <div class="flex gap-2">
          <button type="button" onclick={save} disabled={busy || !edit.name.trim()} class="btn btn-primary gap-2"><Save size={13} /> Save</button>
          <button type="button" disabled={busy} onclick={closeEditor} class="btn btn-ghost btn-sm">Cancel</button>
        </div>
      </div>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="card space-y-4">
      <h2 class="card-header mb-0! flex items-center gap-2"><Upload size={14} class="text-success-300" /> Give templates to a player</h2>
      {#if !canManage}<p class="hint">You need <code>MODS_MANAGE</code> to hand out Pals.</p>{/if}
      <Field group label="Player" hint="UserId or PlayerUID.">
        <IdPicker kind="player" label="Player" bind:value={player} disabled={!canManage || busy} />
      </Field>
      <div class="border-surface-700/50 max-h-40 space-y-1 overflow-y-auto rounded border p-2">
        {#each templateRows as { file: f, key } (key)}
          <label class="flex cursor-pointer items-center gap-2 text-sm {f.example ? 'text-muted' : 'text-surface-100'}">
            <input type="checkbox" checked={give.includes(f.name)} onchange={() => toggleGive(f.name)} disabled={!canManage || busy || !f.json || f.example} />
            <span class="font-mono">{f.name}</span>
          </label>
        {:else}
          <p class="hint">No templates yet.</p>
        {/each}
      </div>
      <button type="button" onclick={doGive} disabled={busy || !canManage || !player.trim() || give.length === 0 || !!idle} class="btn btn-primary">Give</button>
      {#if idle}<p class="text-warning-300 text-sm">{idle}</p>{/if}
    </div>

    <div class="card space-y-4">
      <h2 class="card-header mb-0! flex items-center gap-2"><Sparkles size={14} class="text-secondary-300" /> Summon a Pal</h2>
      <div class="pill-group" role="tablist" aria-label="Summon source">
        {#each ['template', 'palid'] as s (s)}
          <button type="button" role="tab" aria-selected={summonSource === s} onclick={() => (summonSource = s)}>
            {s === 'template' ? 'From a template' : 'By Pal ID'}
          </button>
        {/each}
      </div>
      {#if summonSource === 'template'}
        <select bind:value={summonTemplate} class="input w-full font-mono" disabled={!canManage} aria-label="Template">
          <option value="" disabled selected>Select a template</option>
          {#each giveable as { file: f, key } (key)}<option value={f.name}>{f.name}</option>{/each}
        </select>
      {:else}
        <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
          <Field group label="Pal ID"><IdPicker kind="pal" label="Pal ID" bind:value={summonPal} disabled={!canManage} /></Field>
          <Field label="Level"><input type="number" min="1" max="255" bind:value={level} class="input font-mono" disabled={!canManage} /></Field>
        </div>
      {/if}
      <Field label="Map coordinates" hint="/getpos <UserId> on the Commands page gives them.">
        <div class="grid grid-cols-3 gap-2">
          <input type="number" step="any" bind:value={at.x} placeholder="X" class="input font-mono" disabled={!canManage} aria-label="X" />
          <input type="number" step="any" bind:value={at.y} placeholder="Y" class="input font-mono" disabled={!canManage} aria-label="Y" />
          <input type="number" step="any" bind:value={at.z} placeholder="Z" class="input font-mono" disabled={!canManage} aria-label="Z" />
        </div>
      </Field>
      <div class="flex flex-wrap gap-x-5 gap-y-2 text-sm">
        <label class="flex cursor-pointer items-center gap-2"><input type="checkbox" bind:checked={flags.uncapturable} disabled={!canManage} /> Uncapturable</label>
        <label class="flex cursor-pointer items-center gap-2"><input type="checkbox" bind:checked={flags.disableAI} disabled={!canManage} /> Disable AI</label>
      </div>
      <button type="button" onclick={doSummon} disabled={busy || !canManage || !!idle || !validPosition || (summonSource === 'template' ? !summonTemplate : !summonPal.trim() || !validLevel)} class="btn btn-primary">Summon</button>
      {#if summoned}<JsonView value={summoned} limit={2000} />{/if}
    </div>

    <p class="hint px-1">
      A template's <code>HP</code> becomes the summoned Pal's maximum HP. Import rules in <code>Pals/ImportRules/</code> can block or adjust a template.
    </p>
  </div>
</div>

<ConfirmDialog open={deleting !== null} title="Delete Pal file" variant="danger" confirmText="Delete"
               message={deleting ? `Delete ${deleting}.json? Commands and REST calls that name it stop working.` : ''}
               onconfirm={() => deleting && remove(deleting)} oncancel={() => (deleting = null)} />
