<script lang="ts">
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
  import { FileJson, Plus, Save, Sparkles, Trash2, Upload } from '@lucide/svelte';

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  const KINDS: { id: PalsKind; label: string; dir: string }[] = [
    { id: 'template', label: 'Templates', dir: 'Pals/Templates' },
    { id: 'summon', label: 'Summons', dir: 'Pals/Summons' },
    { id: 'rule', label: 'Import rules', dir: 'Pals/ImportRules' },
  ];

  let kind = $state<PalsKind>('template');
  let files = $state<Record<PalsKind, PalsFile[]>>({ template: [], summon: [], rule: [] });
  let open = $state<string | null>(null);
  // Editing: `name` empty means a new file.
  let edit = $state<{ name: string; content: string } | null>(null);
  let deleting = $state<string | null>(null);
  let busy = $state(false);

  // "Use it" forms.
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
  async function load(which: PalsKind, mine = ++pass) {
    try {
      const r = await pd.pals(which);
      if (mine === pass) files = { ...files, [which]: r.files };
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
    edit = { name: file?.name ?? '', content: file ? JSON.stringify(file.json ?? {}, null, 2) : '{\n}\n' };
  }

  async function save() {
    if (!edit) return;
    try {
      JSON.parse(edit.content);
    } catch (e: any) {
      addToast(`Not valid JSON: ${e.message}`, 'error');
      return;
    }
    busy = true;
    try {
      const r = await pd.savePal(kind, edit.name.trim() || 'new', edit.content);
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
    try {
      addToast((await pd.deletePal(kind, name)).message, 'success');
      open = null;
      await load(kind);
    } catch (e: any) {
      addToast(`Delete failed: ${e.message}`, 'error');
    }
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

  async function doSummon() {
    const [x, y, z] = [Number(at.x), Number(at.y), Number(at.z)];
    if ([x, y, z].some((n) => !Number.isFinite(n))) {
      addToast('X, Y and Z must be numbers', 'error');
      return;
    }
    busy = true;
    try {
      // Exactly one of PalID or PalTemplate; coordinates come from /getpos.
      const body = summonSource === 'template'
        ? { PalTemplate: `${summonTemplate}.json`, X: x, Y: y, Z: z, Uncapturable: flags.uncapturable, DisableAI: flags.disableAI }
        : { PalID: summonPal.trim(), X: x, Y: y, Z: z, Level: Number(level) || 1, Uncapturable: flags.uncapturable, DisableAI: flags.disableAI };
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
  const giveable = $derived(templateRows.filter((row) => !row.file.example));
  const idle = $derived(!$isServerRunning ? 'Start the server first.' : '');
</script>

<div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
  <div class="space-y-4 lg:col-span-2">
    <div class="card">
      <div class="flex flex-wrap items-center gap-2 mb-3">
        <h2 class="card-header !mb-0 flex items-center gap-2"><FileJson size={13} class="text-purple-400" /> Pal files</h2>
        <div class="flex border border-deep-600/40" role="tablist" aria-label="Pal file kind">
          {#each KINDS as k (k.id)}
            <button role="tab" aria-selected={kind === k.id} onclick={() => { kind = k.id; open = null; }}
                    class="text-xs px-3 py-1.5 uppercase tracking-wider font-semibold transition-colors {k.id !== 'template' ? 'border-l border-deep-600/40' : ''}
                           {kind === k.id ? 'bg-pal-500/15 text-strong' : 'text-deep-400 hover:text-deep-200'}">
              {k.label} <span class="font-mono text-deep-400">{files[k.id].length}</span>
            </button>
          {/each}
        </div>
        <span class="flex-1"></span>
        <span class="text-[10px] text-deep-400 font-mono">PalDefender/{KINDS.find((k) => k.id === kind)?.dir}</span>
        {#if canManage}
          <button onclick={() => startEdit()} class="btn-primary text-xs px-3 py-1.5 flex items-center gap-1"><Plus size={12} /> New</button>
        {/if}
      </div>

      {#if list.length === 0}
        <p class="text-deep-400 text-center py-6 text-xs">No {kind} files. PalDefender creates its example files the first time the server starts with it.</p>
      {:else}
        <div class="divide-y divide-deep-700/20">
          {#each list as { file: f, key } (key)}
            <div class="text-xs">
              <button class="w-full flex items-center gap-3 p-2 text-left hover:bg-deep-800/40" onclick={() => (open = open === f.name ? null : f.name)} aria-expanded={open === f.name}>
                <span class="min-w-0 flex-1">
                  <span class="font-medium text-strong">{f.name}{#if f.example}<span class="ml-2 px-1.5 py-0.5 border border-deep-600/40 text-[10px] uppercase tracking-wider text-deep-400">example</span>{/if}</span>
                  {#if f.json === null}<span class="ml-2 text-red-300">not a JSON object</span>{/if}
                </span>
                <span class="text-deep-400 font-mono">{fmtBytes(f.size)} · {new Date(f.modified * 1000).toLocaleString()}</span>
              </button>
              {#if open === f.name}
                <div class="px-2 pb-3 space-y-2">
                  <JsonView value={f.json ?? 'unreadable'} />
                  {#if canManage}
                    <div class="flex gap-2">
                      <button onclick={() => startEdit(f)} class="btn-ghost text-xs px-3 py-1 border border-deep-600/30">Edit</button>
                      <button onclick={() => (deleting = f.name)} class="btn-ghost text-xs px-3 py-1 text-red-300 border border-red-600/30">Delete</button>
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
      <div class="card space-y-3">
        <h2 class="card-header">{edit.name ? `Edit ${edit.name}` : `New ${kind} file`}</h2>
        {#if !edit.name}
          <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Name (without .json)</span>
            <input type="text" bind:value={edit.name} class="input w-full text-xs py-1.5 font-mono" spellcheck="false" placeholder="my_anubis" /></label>
        {/if}
        <textarea bind:value={edit.content} rows="12" class="input w-full text-xs py-1.5 font-mono leading-5" spellcheck="false" aria-label="JSON content"></textarea>
        <div class="flex gap-2">
          <button onclick={save} disabled={busy || !edit.name.trim()} class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Save size={12} /> Save</button>
          <button onclick={() => (edit = null)} class="btn-ghost text-xs py-1.5 px-4">Cancel</button>
        </div>
      </div>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="card space-y-3">
      <h2 class="card-header flex items-center gap-2"><Upload size={13} class="text-teal-400" /> Give templates to a player</h2>
      {#if !canManage}<p class="text-[11px] text-deep-400">You need MODS_MANAGE to hand out Pals.</p>{/if}
      <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Player (UserId or PlayerUID)</span>
        <input type="text" bind:value={player} class="input w-full text-xs py-1.5 font-mono" spellcheck="false" placeholder="steam_…" disabled={!canManage} /></label>
      <div class="max-h-36 overflow-y-auto border border-deep-600/40 p-2 space-y-1">
        {#each templateRows as { file: f, key } (key)}
          <label class="flex items-center gap-2 cursor-pointer text-xs {f.example ? 'text-deep-400' : 'text-deep-200'}">
            <input type="checkbox" checked={give.includes(f.name)} onchange={() => toggleGive(f.name)} disabled={!canManage} class="accent-pal-500" />
            <span class="font-mono">{f.name}</span>
          </label>
        {:else}
          <p class="text-[11px] text-deep-400">No templates yet.</p>
        {/each}
      </div>
      <button onclick={doGive} disabled={busy || !canManage || !player.trim() || give.length === 0 || !!idle} class="btn-primary text-xs py-1.5 px-4 disabled:opacity-40">Give</button>
      {#if idle}<p class="text-[11px] text-yellow-300">{idle}</p>{/if}
    </div>

    <div class="card space-y-3">
      <h2 class="card-header flex items-center gap-2"><Sparkles size={13} class="text-purple-300" /> Summon a Pal</h2>
      <div class="flex border border-deep-600/40 text-xs" role="tablist" aria-label="Summon source">
        {#each ['template', 'palid'] as s (s)}
          <button role="tab" aria-selected={summonSource === s} onclick={() => (summonSource = s)}
                  class="flex-1 px-3 py-1.5 uppercase tracking-wider font-semibold {s === 'palid' ? 'border-l border-deep-600/40' : ''}
                         {summonSource === s ? 'bg-pal-500/15 text-strong' : 'text-deep-400 hover:text-deep-200'}">
            {s === 'template' ? 'From a template' : 'By Pal ID'}
          </button>
        {/each}
      </div>
      {#if summonSource === 'template'}
        <select bind:value={summonTemplate} class="input w-full text-xs py-1.5 font-mono" disabled={!canManage} aria-label="Template">
          <option value="" disabled selected>Select a template</option>
          {#each giveable as { file: f, key } (key)}<option value={f.name}>{f.name}</option>{/each}
        </select>
      {:else}
        <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Pal ID</span>
          <input type="text" bind:value={summonPal} class="input w-full text-xs py-1.5 font-mono" spellcheck="false" placeholder="Sheepball" disabled={!canManage} /></label>
        <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Level</span>
          <input type="number" min="1" max="255" bind:value={level} class="input w-full text-xs py-1.5 font-mono" disabled={!canManage} /></label>
      {/if}
      <div class="grid grid-cols-3 gap-2 text-xs">
        <label class="block"><span class="block text-deep-400 mb-1">X</span><input type="number" step="any" bind:value={at.x} class="input w-full text-xs py-1.5 font-mono" disabled={!canManage} /></label>
        <label class="block"><span class="block text-deep-400 mb-1">Y</span><input type="number" step="any" bind:value={at.y} class="input w-full text-xs py-1.5 font-mono" disabled={!canManage} /></label>
        <label class="block"><span class="block text-deep-400 mb-1">Z</span><input type="number" step="any" bind:value={at.z} class="input w-full text-xs py-1.5 font-mono" disabled={!canManage} /></label>
      </div>
      <p class="text-[10px] text-deep-400">Map coordinates — <code class="font-mono">/getpos &lt;UserId&gt;</code> on the Commands tab gives them.</p>
      <div class="flex flex-wrap gap-x-4 gap-y-1 text-xs text-deep-300">
        <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={flags.uncapturable} disabled={!canManage} class="accent-pal-500" /> Uncapturable</label>
        <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={flags.disableAI} disabled={!canManage} class="accent-pal-500" /> Disable AI</label>
      </div>
      <button onclick={doSummon} disabled={busy || !canManage || !!idle || (summonSource === 'template' ? !summonTemplate : !summonPal.trim())}
              class="btn-primary text-xs py-1.5 px-4 disabled:opacity-40">Summon</button>
      {#if summoned}<JsonView value={summoned} limit={2000} />{/if}
    </div>

    <p class="text-[10px] text-deep-400 leading-relaxed">
      A template's <code class="font-mono">HP</code> becomes the summoned Pal's maximum HP. Import rules in <code class="font-mono">Pals/ImportRules/</code> can block or adjust a template.
    </p>
  </div>
</div>

<ConfirmDialog open={deleting !== null} title="Delete Pal file" variant="danger" confirmText="Delete"
               message={deleting ? `Delete ${deleting}.json? Commands and REST calls that name it stop working.` : ''}
               onconfirm={() => deleting && remove(deleting)} oncancel={() => (deleting = null)} />
