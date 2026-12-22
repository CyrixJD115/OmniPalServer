<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirty);
  /**
   * The message of the day: the lines PalDefender sends a player when they
   * join, in order, with `{Placeholder}` values filled in by the mod. It is
   * the `MOTD` array of Config.json, edited here rather than among the other
   * settings because it is the one thing players read.
   */
  import { pd } from '$lib/paldefender/api';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { Save, RotateCw, Plus, Trash2, ArrowUp, ArrowDown, Eye } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  /** The placeholders the mod documents; the sample shows how a line reads. */
  const PLACEHOLDERS: [string, string][] = [
    ['ServerName', 'My Server'], ['PlayerName', 'PalTamer'], ['Difficulty', 'None'], ['DeathPenalty', 'All'],
    ['AllowGlobalPalboxExport', 'False'], ['AllowGlobalPalboxImport', 'False'], ['IsPvP', 'False'], ['IsHardcore', 'False'],
  ];

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  let saved = $state<string[]>([]);
  let lines = $state<string[]>([]);
  let exists = $state(false);
  let loading = $state(true);
  let busy = $state(false);
  let focused = $state<number | null>(null);

  let epoch = 0;
  async function load() {
    const mine = ++epoch;
    try {
      const r = await pd.config();
      if (mine !== epoch) return;
      const motd = Array.isArray(r.config?.MOTD) ? (r.config!.MOTD as unknown[]).map(String) : [];
      exists = r.exists && r.config !== null;
      saved = structuredClone(motd);
      lines = structuredClone(motd);
      focused = null;
    } catch (e: any) {
      addToast(e.message, 'error');
    }
    if (mine === epoch) loading = false;
  }
  $effect(() => {
    $activeInstanceId;
    loading = true;
    void load();
  });

  const dirty = $derived(JSON.stringify(lines) !== JSON.stringify(saved));
  function setLine(i: number, value: string) {
    lines = lines.map((l, j) => (j === i ? value : l));
  }
  function add() {
    lines = [...lines, ''];
    focused = lines.length - 1;
  }
  function remove(i: number) {
    lines = lines.filter((_, j) => j !== i);
    if (focused === i) focused = null;
    else if (focused !== null && focused > i) focused--;
  }
  function move(i: number, dir: -1 | 1) {
    const to = i + dir;
    if (to < 0 || to >= lines.length) return;
    if (focused === i) focused = to;
    else if (focused === to) focused = i;
    lines = lines.map((l, j) => (j === i ? lines[to] : j === to ? lines[i] : l));
  }
  /** Append a placeholder to the line being edited (the last one touched). */
  function insert(name: string) {
    if (!canManage) return;
    const at = focused ?? lines.length - 1;
    if (at < 0) { add(); lines = ['']; }
    setLine(Math.max(0, at), `${lines[Math.max(0, at)]}{${name}}`);
  }
  function preview(line: string): string {
    let out = line;
    for (const [name, sample] of PLACEHOLDERS) out = out.replaceAll(`{${name}}`, sample);
    return out;
  }
  const shown = $derived(lines.length ? lines : ['']);

  async function save() {
    busy = true;
    try {
      await pd.saveConfig({ MOTD: lines.map((l) => l.trim()).filter(Boolean) });
      addToast('MOTD saved — players see it at their next join; a reload applies it now', 'success', 8000);
      await load();
    } catch (e: any) {
      addToast(`Save failed: ${e.message}`, 'error', 8000);
    }
    busy = false;
  }

  async function reload() {
    busy = true;
    try {
      await pd.call('POST', 'ReloadConfig');
      addToast('PalDefender reloaded its configuration', 'success');
    } catch (e: any) {
      addToast(`Reload failed: ${e.message} — a restart always applies it`, 'error', 9000);
    }
    busy = false;
  }
</script>

{#if loading}
  <div class="card h-40 animate-pulse"></div>
{:else if !exists}
  <EmptyState icon={Eye} title="PalDefender has not written its settings yet">
    <p>The mod creates <code>PalDefender/Config.json</code> the first time the server starts with it loaded. Start the server once; the MOTD can then be edited here.</p>
  </EmptyState>
{:else}
  <div class="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,22rem)]">
    <div class="card space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 class="card-header mb-1!">Messages</h2>
          <p class="hint">One message per line, sent in this order when a player joins. Blank lines are dropped on save.</p>
        </div>
        {#if canManage}
          <button type="button" onclick={add} class="btn btn-neutral btn-sm gap-2"><Plus size={13} /> Add a line</button>
        {/if}
      </div>

      <div class="space-y-2">
        {#each shown as line, i (i)}
          <div class="flex items-center gap-2">
            <span class="text-muted w-5 shrink-0 text-right font-mono text-xs">{i + 1}</span>
            <input type="text" value={line} disabled={!canManage} maxlength="200" aria-label="Message {i + 1}"
                   oninput={(e) => setLine(i, e.currentTarget.value)} onfocus={() => (focused = i)}
                   class="input flex-1" placeholder={i === 0 ? 'Welcome to {ServerName}, {PlayerName}!' : 'Another line'} />
            {#if canManage}
              <div class="flex shrink-0 gap-0.5">
                <button type="button" onclick={() => move(i, -1)} disabled={i === 0} class="btn btn-ghost btn-icon" title="Move up"><ArrowUp size={12} /></button>
                <button type="button" onclick={() => move(i, 1)} disabled={i === lines.length - 1} class="btn btn-ghost btn-icon" title="Move down"><ArrowDown size={12} /></button>
                <button type="button" onclick={() => remove(i)} class="btn btn-ghost btn-icon text-error-300" title="Remove this line"><Trash2 size={12} /></button>
              </div>
            {/if}
          </div>
        {/each}
      </div>

      <div class="well space-y-1.5 p-4 text-sm">
        <p class="form-label mb-0!">A player sees</p>
        {#each shown.filter((l) => l.trim()) as line, i (i)}
          <p class="text-surface-100">{preview(line)}</p>
        {:else}
          <p class="text-muted">Nothing yet — add a line above.</p>
        {/each}
      </div>

      {#if canManage}
        <div class="flex flex-wrap items-center gap-3">
          <button type="button" onclick={save} disabled={busy || !dirty} class="btn btn-primary gap-2"><Save size={13} /> Save MOTD</button>
          <button type="button" onclick={reload} disabled={busy || !$isServerRunning} class="btn btn-ghost btn-sm gap-2"
                  title="Ask the running mod to re-read its files (needs its REST API enabled)"><RotateCw size={12} /> Apply now</button>
          {#if dirty}<span class="text-warning-300 text-xs font-semibold tracking-wider uppercase">Unsaved changes</span>{/if}
        </div>
      {:else}
        <Callout tone="info">Read-only: you need <code>MODS_MANAGE</code> to change the MOTD.</Callout>
      {/if}
    </div>

    <div class="space-y-4">
      <div class="card">
        <h2 class="card-header">Placeholders</h2>
        <p class="hint mb-3">Click one to add it to the line you were editing. PalDefender fills each in for every player.</p>
        <div class="flex flex-wrap gap-1.5">
          {#each PLACEHOLDERS as [name] (name)}
            <button type="button" onclick={() => insert(name)} disabled={!canManage}
                    class="chip chip-primary font-mono normal-case tracking-normal">{`{${name}}`}</button>
          {/each}
        </div>
      </div>
      <div class="card text-sm leading-relaxed">
        <h2 class="card-header">Good to know</h2>
        <ul class="text-surface-200 list-disc space-y-1.5 pl-5">
          <li>Messages are sent when a player joins.</li>
          <li>Saving writes <code>Config.json</code>; the mod reads it at boot. <b>Apply now</b> asks the running mod to re-read it.</li>
          <li>The game has a message of the day of its own (<a href="/properties" class="text-primary-400 hover:underline">World Settings</a>); both are shown when a player joins.</li>
        </ul>
      </div>
    </div>
  </div>
{/if}
