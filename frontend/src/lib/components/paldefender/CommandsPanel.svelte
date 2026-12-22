<script lang="ts">
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { pd, type PdCatalog, type CommandRequest, type CommandPreview } from '$lib/paldefender/api';
  import { activePermissions, activeInstance } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { Copy, History, Play, Plus, RefreshCw, TerminalSquare, Trash2, Zap } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import Field from '$components/ui/Field.svelte';
  import ConfirmDialog from '$components/ui/ConfirmDialog.svelte';
  import IdPicker from './IdPicker.svelte';

  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
  import { totalXp, type ProgressionResponse } from '$lib/paldefender/progression';

  let catalog = $state.raw<PdCatalog | null>(null);
  let error = $state('');
  let busy = $state(false);
  let category = $state('');
  let filter = $state('');
  let name = $state('give');
  let variant = $state(0);
  let values = $state<Record<string, string>>({ player: '', item: '', amount: '' });
  let items = $state([{ item: '', amount: '' }]);
  let manual = $state(false);
  let raw = $state('');
  let history = $state<{ at: string; command: string; output: string; failed: boolean }[]>([]);
  let pending = $state.raw<CommandPreview | null>(null);
  let result = $state.raw<{ key: string; plan?: CommandPreview; error?: string } | null>(null);
  let restartNeeded = $state(false);
  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));
  const rcon = $derived(catalog?.rcon);
  const ready = $derived(canManage && $isServerRunning && rcon?.enabled && rcon.password_set && !restartNeeded);
  const commands = $derived(catalog?.commands ?? []);
  const categories = $derived([...new Set(commands.map(c => c.category))]);
  const command = $derived(commands.find(c => c.name === name));
  const options = $derived(commands.filter(c => (!category || c.category === category)
    && `/${c.name} ${c.summary} ${c.category}`.toLowerCase().includes(filter.trim().toLowerCase())));
  const fields = $derived(command?.forms[variant] ?? []);
  const quick = [
    ['give', 'Give item'], ['giveitems', 'Bundle'], ['givepal', 'Give Pal'], ['give_exp', 'XP'],
    ['level', 'Level'], ['tp', 'Teleport'], ['spawnpal', 'Spawn'], ['learntech', 'Technology'],
  ];
  const labels: Record<string, string> = {
    player: 'Player', target: 'Destination player', current_xp: 'Current total XP', location: 'Fast travel point',
    x: 'Map X', y: 'Map Y', z: 'Z', pal: 'Pal', npc: 'NPC', egg: 'Egg', item: 'Item', tech: 'Technology',
    nickname: 'New name', ip: 'IP address', type: 'Message type', summon: 'Summon file', template: 'Pal template',
  };
  const hints: Record<string, string> = {
    filters: 'unused days=30 builds<=5', containers: 'items armor weapons', filter: 'ID Anubis Level>10 Limit 1',
    current_xp: 'Total earned, including progress', amount: '1', count: '1', level: '1',
  };
  const pickers = ['player','target','item','pal','npc','egg','location','tech','template','summon'];
  const formLabel = (form: string[]) => form.includes('target') ? 'To player' : form.includes('location') ? 'Travel point'
    : form.includes('x') ? 'Coordinates' : form.includes('setting') ? 'Read or change' : 'List settings';

  async function load() {
    try { catalog = await pd.commands(); error = ''; }
    catch (e: any) { error = e.message; }
  }
  onMount(() => {
    const state = page.state as { player?: string; instance?: string };
    if (state.instance === $activeInstance?.id && typeof state.player === 'string') values.player = state.player;
    void load();
  });
  $effect(() => { if (!$isServerRunning) restartNeeded = false; });

  function pick(next: string, form = 0, args: CommandPreview['args'] = { player: values.player ?? '' }) {
    xpSource = null;
    const spec = commands.find(c => c.name === next);
    if (!spec) return;
    const newValues: Record<string, string> = { player: values.player ?? '' };
    for (const field of spec.forms[form] ?? []) {
      const k = field.replace(/\?$/, '');
      const v = args[k];
      newValues[k] = typeof v === 'string' ? v : catalog?.choices[k]?.[0] ?? '';
    }
    name = next;
    variant = form;
    values = newValues;
    items = Array.isArray(args.items) ? args.items.map(({ item, amount }) => ({ item, amount: amount ?? '' })) : [{ item: '', amount: '' }];
    manual = false;
  }

  function select(next: string) {
    category = '';
    filter = '';
    pick(next);
  }

  const request = $derived.by((): CommandRequest | null => {
    if (manual) return raw.trim() ? { command: raw } : null;
    if (!options.length || !command?.rcon) return null;
    const args: Record<string, unknown> = {};
    for (const k of fields) {
      const key = k.replace(/\?$/, '');
      if (key === 'items') {
        if (items.some(row => !row.item.trim())) return null;
        args.items = items.map(row => row.amount.trim() ? { ...row } : { item: row.item });
      } else if (values[key]?.trim()) args[key] = values[key];
      else if (!k.endsWith('?')) return null;
    }
    return { name, args };
  });
  const requestKey = $derived(JSON.stringify(request));
  const plan = $derived(result?.key === requestKey ? result.plan : undefined);
  const problem = $derived(result?.key === requestKey ? result.error : undefined);

  $effect(() => {
    const body = request, key = requestKey;
    if (!body) return;
    let current = true;
    const delay = setTimeout(async () => {
      try {
        const preview = await pd.preview(body);
        if (current) result = { key, plan: preview };
      } catch (e: any) {
        if (current) result = { key, error: e.message };
      }
    }, 220);
    return () => { current = false; clearTimeout(delay); };
  });

  let readingXp = $state(false);
  let xpSource = $state<{ player: string; level: number; exp: number } | null>(null);
  const canReadXp = $derived($isServerRunning && $overview?.rest.enabled && $activePermissions.includes('PLAYERS_VIEW'));
  $effect(() => {
    if (xpSource && (values.player !== xpSource.player || String(xpSource.exp) !== values.current_xp)) {
      if (values.player !== xpSource.player && String(xpSource.exp) === values.current_xp) values.current_xp = '';
      xpSource = null;
    }
  });

  async function readXp() {
    const player = values.player?.trim();
    if (!catalog || readingXp || !canReadXp || !player || !/^[a-z0-9_-]+$/i.test(player)) return;
    const target = values;
    readingXp = true;
    try {
      const reply = await pd.call<ProgressionResponse>('GET', 'progression/' + encodeURIComponent(player));
      if (manual || values !== target || values.player.trim() !== player) return;
      const result = totalXp(reply, player, catalog.player_xp);
      values.current_xp = String(result.exp);
      xpSource = { player: values.player, ...result };
    } catch (e: any) { addToast(e.message, 'error', 8000); }
    finally { readingXp = false; }
  }

  function editLine(line: string) {
    raw = line;
    manual = true;
  }
  function parse() {
    if (!plan?.known) return;
    category = filter = '';
    pick(plan.name, plan.variant, plan.args);
  }
  async function enableRcon() {
    if (busy || !canManage) return;
    busy = true;
    try {
      addToast((await pd.enableRcon()).message, 'success', 8000);
      restartNeeded = $isServerRunning;
      await load();
    } catch (e: any) { addToast(e.message, 'error'); }
    finally { busy = false; }
  }
  async function run(review: CommandPreview, confirmed = false) {
    if (!ready || busy || readingXp || review !== plan) return;
    if (review.destructive && !confirmed) { pending = review; return; }
    pending = null;
    busy = true;
    const at = new Date().toLocaleTimeString();
    try {
      // Send exactly the line the user reviewed. Never retry a grant on timeout.
      const r = await pd.runCommand({ command: review.command }, confirmed);
      // A grant changes the total we measured. Require a fresh reading
      // before another level calculation for this character.
      if (review.name === 'level' && !manual && review === plan) values.current_xp = '';
      const output = r.error?.message ?? (r.data != null ? JSON.stringify(r.data, null, 2) : r.output || 'No output. Verify the effect in game before repeating.');
      history = [{ at, command: r.rcon_command, output, failed: !r.success }, ...history].slice(0, 50);
    } catch (e: any) {
      history = [{ at, command: review.rcon_command, output: e.message, failed: true }, ...history].slice(0, 50);
      addToast(e.message, 'error', 8000);
    } finally { busy = false; }
  }

  async function copy(line: string) {
    try { await navigator.clipboard.writeText(line); addToast('Command copied', 'info'); }
    catch { addToast('Select the command to copy it manually', 'info'); }
  }
</script>

{#if error}
  <Callout tone="danger">{error} <button class="btn btn-ghost btn-sm" onclick={load}>Retry</button></Callout>
{/if}
{#if !catalog && !error}
  <div class="card h-52 animate-pulse"></div>
{:else if catalog && rcon}
  <div class="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,1fr)_18rem]">
    <div class="min-w-0 space-y-4">
      <div class="card space-y-4">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="card-header mb-0! flex items-center gap-2"><TerminalSquare size={16} class="text-primary-300" /> Command builder</h2>
          <div class="segmented" role="group" aria-label="Editor">
            <button type="button" aria-pressed={!manual} onclick={() => manual = false}>Fields</button>
            <button type="button" aria-pressed={manual} onclick={() => { if (!manual) editLine(plan?.command ?? raw); }}>Command line</button>
          </div>
        </div>
        {#if manual}
          <Field label="Command line" hint='Try /give steam_1 Gold Coin 10 or /tp steam_1 Hill of Beginnings. In bundles, quote names with spaces as in /giveitems steam_1 "Gold Coin":10 Sword.'>
            <input bind:value={raw} class="input font-mono" placeholder="/give steam_… Money 100" spellcheck="false" />
          </Field>
          <button class="btn btn-neutral btn-sm" disabled={!plan?.known} onclick={parse}>Load into fields</button>
        {:else}
          <div class="flex flex-wrap gap-1.5" role="group" aria-label="Quick commands">
            {#each quick as [key, title]}
              <button type="button" class="btn btn-sm {name === key ? 'btn-primary' : 'btn-neutral'}" aria-pressed={name === key} onclick={() => select(key)}>{title}</button>
            {/each}
          </div>
          <div class="grid gap-3 sm:grid-cols-2">
            <Field label="Search commands">
              <input class="input" type="search" bind:value={filter} placeholder="Command, action or section"
                     oninput={(e) => { category = ''; filter = e.currentTarget.value; if (options.length) pick(options.find(c => c.name === filter.trim().toLowerCase().replace(/^\//, ''))?.name ?? options[0].name); }} />
            </Field>
            <Field label="Section">
              <select class="input" value={category} onchange={(e) => { category = e.currentTarget.value; filter = ''; if (options.length) pick(options[0].name); }}>
                <option value="">All sections</option>
                {#each categories as group}<option>{group}</option>{/each}
              </select>
            </Field>
          </div>
          {#if options.length && command}
            <Field label="Command">
              <select class="input w-full font-mono" value={name} onchange={(e) => pick(e.currentTarget.value)}>
                {#each options as c (c.name)}
                  <option value={c.name}>{c.helper ? 'Level calculator' : '/' + c.name} · {c.category}{c.rcon ? '' : ' (chat only)'}</option>
                {/each}
              </select>
            </Field>
            <div class="well space-y-1 p-3 text-sm">
              <p class="text-primary-200 font-mono break-words">{command.syntax}</p>
              <p class="text-surface-200">{command.summary}</p>
              {#if !command.rcon}<p class="text-warning-300">Available in game chat only.</p>{/if}
            </div>
            {#if command.forms.length > 1}
              <div class="flex flex-wrap gap-2" role="group" aria-label="Command form">
                {#each command.forms as form, i}
                  <button class="btn btn-sm {variant === i ? 'btn-primary' : 'btn-neutral'}" aria-pressed={variant === i}
                          onclick={() => pick(name, i, { player: values.player })}>{formLabel(form)}</button>
                {/each}
              </div>
            {/if}
            <div class="grid gap-3 sm:grid-cols-2">
              {#each fields as field (field)}
                {@const key = field.replace(/\?$/, '')}
                {@const label = labels[key] ?? key[0].toUpperCase() + key.slice(1)}
                {#if key === 'items'}
                  <div class="space-y-2 sm:col-span-2">
                    {#each items as row, i (i)}
                      <div class="grid grid-cols-[minmax(0,1fr)_5.5rem_auto] items-end gap-2">
                        <Field label="Item {i + 1}" group><IdPicker kind="item" label="Item {i + 1}" bind:value={row.item} /></Field>
                        <Field label="Amount"><input class="input" inputmode="numeric" placeholder="1" bind:value={row.amount} /></Field>
                        <button class="btn btn-ghost btn-icon" aria-label="Remove item {i + 1}" disabled={items.length === 1} onclick={() => items.splice(i, 1)}><Trash2 size={14} /></button>
                      </div>
                    {/each}
                    <button class="btn btn-neutral btn-sm gap-1" onclick={() => items.push({ item: '', amount: '' })}><Plus size={13} /> Add item</button>
                  </div>
                {:else}
                  <Field {label} group={pickers.includes(key)} optional={field.endsWith('?')} class={['filter','message','reason','filters'].includes(key) ? 'sm:col-span-2' : ''}>
                    {#if pickers.includes(key)}
                      <IdPicker kind={key} {label} bind:value={values[key]} />
                    {:else if catalog.choices[key]}
                      <select class="input" bind:value={values[key]}>
                        {#each catalog.choices[key] as option}<option>{option}</option>{/each}
                      </select>
                    {:else}
                      <input class="input font-mono" bind:value={values[key]} readonly={key === 'current_xp' && readingXp} placeholder={name === 'setting' ? '' : hints[key] ?? ''}
                             inputmode={['level','amount','current_xp'].includes(key) ? 'numeric' : 'text'} spellcheck="false" />
                    {/if}
                  </Field>
                {/if}
              {/each}
            </div>
            {#if name === 'level'}
              <div class="flex flex-wrap items-center gap-2">
                {#if canReadXp}
                  <button class="btn btn-neutral btn-sm gap-1" disabled={readingXp || !/^[a-z0-9_-]+$/i.test(values.player?.trim() ?? '')} onclick={readXp}>
                    <RefreshCw size={13} /> {readingXp ? 'Reading…' : 'Read player XP'}
                  </button>
                {/if}
                <p class="hint">{xpSource ? `Level ${xpSource.level} · ${xpSource.exp} XP when last read. Refresh before sending.` : 'Use the total earned across all levels, including current progress.'}</p>
              </div>
            {/if}
          {:else}
            <p class="hint">No commands match. <button class="underline" onclick={() => select('give')}>Clear search</button></p>
          {/if}
        {/if}
        <div class="border-surface-700/60 space-y-2 border-t pt-3">
          <p class="form-label">RCON preview · {$activeInstance?.name}</p>
          {#if plan}
            <div class="flex flex-wrap items-center gap-2">
              <code class="code-pane min-w-0 flex-1 select-all">{plan.rcon_command}</code>
              <button class="btn btn-ghost btn-icon" aria-label="Copy RCON command" onclick={() => copy(plan.rcon_command)}><Copy size={14} /></button>
              <button type="button" class="btn gap-2 {plan.destructive ? 'btn-danger' : 'btn-primary'}" disabled={!ready || busy || readingXp || !!pending}
                      onclick={() => plan && run(plan)}><Play size={13} /> {plan.destructive ? 'Review' : 'Run'}</button>
            </div>
            {#each plan.notes as note}<p class="hint">{note}</p>{/each}
          {:else}
            <p class="text-sm {problem ? 'text-warning-300' : 'text-muted'}" role="status">{problem || (request ? 'Checking…' : 'Complete the required fields to preview the command.')}</p>
          {/if}
          {#if !canManage}<p class="hint">Sending commands requires MODS_MANAGE.</p>
          {:else if !ready}<p class="text-warning-300 text-sm">{!rcon.enabled ? 'Enable RCON and restart the server.' : restartNeeded ? 'Restart to activate RCON.' : !rcon.password_set ? 'Set an admin password in World Settings.' : 'Start the server to send commands.'}</p>{/if}
        </div>
      </div>
      <div class="card space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2 class="card-header mb-0! flex items-center gap-2"><History size={14} /> History</h2>
          <button type="button" class="btn btn-ghost btn-sm gap-1.5" disabled={history.length === 0}
                  onclick={() => { history = []; }}>
            <Trash2 size={14} /> Clear history
          </button>
        </div>
        {#each history as h, i (i)}
          <div class="rounded border p-2 {h.failed ? 'border-error-500/50' : 'border-surface-700/50'}">
            <div class="flex items-center gap-2 text-xs">
              <span class="text-muted">{h.at}</span>
              <span class="text-primary-200 flex-1 font-mono break-all">{h.command}</span>
              <button onclick={() => editLine(h.command)} class="btn btn-ghost btn-sm">Reuse</button>
            </div>
            <pre class="code-pane mt-2 max-h-64 {h.failed ? 'text-error-300' : ''}">{h.output}</pre>
          </div>
        {:else}
          <p class="hint">Commands and replies will appear here for this visit.</p>
        {/each}
      </div>
    </div>
    <div class="card space-y-3 text-sm">
      <h2 class="card-header mb-0! flex items-center gap-2"><Zap size={14} /> RCON
        <button onclick={load} class="btn btn-ghost btn-icon ml-auto" aria-label="Refresh RCON status"><RefreshCw size={14} /></button>
      </h2>
      <dl class="well grid grid-cols-[1fr_auto] gap-2 p-3">
        <dt class="text-muted">Configured</dt><dd>{rcon.enabled ? 'Enabled' : 'Disabled'}</dd>
        <dt class="text-muted">Port</dt><dd>{rcon.port}</dd>
        <dt class="text-muted">Password</dt><dd>{rcon.password_set ? 'Set' : 'Missing'}</dd>
        <dt class="text-muted">Encoding</dt><dd>{rcon.base64 ? 'Base64' : 'Plain'}</dd>
      </dl>
      {#if canManage && !rcon.enabled}<button class="btn btn-primary" disabled={busy} onclick={enableRcon}>Enable RCON</button>{/if}
      <p class="hint">RCON has full admin access. Check the player ID and preview before sending. A server reply can include a refusal.</p>
      <div class="flex flex-wrap gap-1.5">
        {#each ['version','getrconcmds','getpos','reloadcfg'] as cmd}
          <button class="btn btn-neutral btn-sm font-mono" onclick={() => select(cmd)}>/{cmd}</button>
        {/each}
      </div>
      <p class="hint">RCON omits the chat slash. Run <code>getrconcmds</code> to check which commands your installed build supports.</p>
    </div>
  </div>
{/if}
<ConfirmDialog open={pending !== null} title="Remove player or world data?" variant="danger" confirmText="Run command"
               message={pending ? `${pending.rcon_command} on ${$activeInstance?.name}. This cannot be undone.` : ''}
               onconfirm={() => { if (pending) void run(pending, true); }} oncancel={() => pending = null} />
