<script lang="ts">
  /**
   * PalDefender's admin commands, sent over the game's RCON. The wiki lists
   * 78 of them; the builder follows that list and the command line itself
   * stays editable for anything else. RCON has no player character, so a
   * target player or coordinates must always be given explicitly.
   */
  import { PD_CATEGORIES, PD_COMMANDS, buildCommand, isDestructive, type PdCommand } from '$lib/paldefender/catalog';
  import { pd, type PdRcon } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { Send, TerminalSquare, Zap, History, Play } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import Field from '$components/ui/Field.svelte';

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  let rcon = $state<PdRcon | null>(null);
  let category = $state('Server Management');
  let commandName = $state('/version');
  let values = $state<string[]>([]);
  /** The command that will be sent. */
  let line = $state('/version');
  let pending = $state<string | null>(null);
  let busy = $state(false);
  let history = $state<{ at: string; command: string; output: string; failed: boolean }[]>([]);

  async function load() {
    try {
      rcon = (await pd.commands()).rcon;
    } catch (e: any) {
      addToast(e.message, 'error');
    }
  }
  $effect(() => { void load(); });

  const inCategory = $derived(PD_COMMANDS.filter((c) => c.category === category));
  const command = $derived(PD_COMMANDS.find((c) => c.name === commandName) ?? null);

  // The builder writes the command line. A command with several alternative
  // forms has no fields: its name is placed on the line to be completed.
  $effect(() => {
    if (!command) return;
    line = command.multi ? `${command.name} ` : buildCommand(command, values);
  });

  function pick() {
    values = command ? Array(command.args.length).fill('') : [];
  }

  async function enableRcon() {
    busy = true;
    try {
      addToast((await pd.enableRcon()).message, 'success', 8000);
      await load();
    } catch (e: any) {
      addToast(`Could not enable RCON: ${e.message}`, 'error');
    }
    busy = false;
  }

  async function run(text: string) {
    const cmd = text.trim();
    if (!cmd) return;
    busy = true;
    const at = new Date().toLocaleTimeString();
    try {
      const r = await pd.runCommand(cmd);
      history = [{ at, command: r.command, output: r.output || '(no output)', failed: false }, ...history].slice(0, 50);
    } catch (e: any) {
      history = [{ at, command: cmd, output: e.message, failed: true }, ...history].slice(0, 50);
      addToast(e.message, 'error', 8000);
    }
    busy = false;
  }

  /** Commands that remove player or world data ask first. */
  function submit(text: string) {
    if (!text.trim()) return;
    if (isDestructive(text)) pending = text.trim();
    else void run(text);
  }

  function reuse(text: string) {
    line = text;
  }
</script>


{#if !canManage}
  <Callout tone="info">Read-only: you need <code>MODS_MANAGE</code> on this instance to send commands.</Callout>
{/if}

{#if rcon && !rcon.enabled}
  <Callout tone="warning">
    <p class="mb-1 font-semibold">RCON is switched off for this server.</p>
    <p class="mb-2">PalDefender's commands travel over the game's RCON port, so nothing can be sent until it is on.</p>
    <div class="flex flex-wrap items-center gap-3">
      {#if canManage}
        <button type="button" onclick={enableRcon} disabled={busy} class="btn btn-primary gap-2"><Zap size={13} /> Enable RCON</button>
      {/if}
      <span class="text-xs">Sets <code>RCONEnabled=True</code> in the world settings; restart the server to apply.</span>
    </div>
  </Callout>
{/if}

<div class="grid grid-cols-1 gap-4 xl:grid-cols-3">
  <div class="space-y-4 xl:col-span-2">
    <div class="card space-y-4">
      <h2 class="card-header mb-0! flex items-center gap-2"><TerminalSquare size={14} class="text-primary-300" /> Build a command</h2>
      <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-3">
        <Field label="Section">
          <select bind:value={category} class="input w-full" onchange={() => { commandName = inCategory[0].name; pick(); }}>
            {#each PD_CATEGORIES as c (c)}<option value={c}>{c}</option>{/each}
          </select>
        </Field>
        <Field label="Command" class="sm:col-span-2">
          <select bind:value={commandName} class="input w-full font-mono" onchange={pick}>
            {#each inCategory as c (c.name)}<option value={c.name}>{c.name}{c.rcon ? '' : ' (chat only)'}</option>{/each}
          </select>
        </Field>
      </div>

      {#if command}
        <div class="well space-y-1 p-4 text-sm">
          <p class="text-primary-200 font-mono break-all">{command.syntax}</p>
          <p class="text-surface-200">{command.summary}</p>
          {#if !command.rcon}
            <p class="text-warning-300">The wiki does not list this command for RCON — it may only work typed in in-game chat.</p>
          {/if}
          {#if command.multi}
            <p class="hint">This command has several forms; complete the command line below.</p>
          {/if}
        </div>

        {#if command && !command.multi && command.args.length > 0}
          <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-3">
            {#each command.args as arg, i (i)}
              <Field label={arg}>
                <input type="text" bind:value={values[i]} class="input font-mono" spellcheck="false" disabled={!canManage} />
              </Field>
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    <div class="card space-y-4">
      <h2 class="card-header mb-0!">Command line</h2>
      <div class="flex flex-wrap gap-2">
        <input type="text" bind:value={line} placeholder="/getpos steam_7656…" class="input min-w-60 flex-1 font-mono" spellcheck="false"
               disabled={!canManage} onkeydown={(e) => { if (e.key === 'Enter') submit(line); }} aria-label="Command" />
        <button type="button" onclick={() => submit(line)} disabled={busy || !canManage || !line.trim()} class="btn btn-primary gap-2">
          <Play size={13} /> Run
        </button>
      </div>
      <div class="space-y-1.5">
        {#if rcon && !rcon.password_set}
          <p class="text-warning-300 text-sm">No admin password is set in the world settings; RCON refuses every command without one.</p>
        {/if}
        {#if !$isServerRunning}
          <p class="text-warning-300 text-sm">The server is not running; commands need a running server.</p>
        {/if}
      </div>
      <p class="hint">
        PalDefender has no <code>/save</code>, <code>/shutdown</code> or <code>/info</code> — use the panel's own server controls for those.
      </p>
    </div>

    <div class="card">
      <h2 class="card-header mb-0! flex items-center gap-2"><History size={14} /> History</h2>
      {#if history.length === 0}
        <EmptyState icon={History} compact title="No commands sent yet." />
      {:else}
        <div class="mt-3 max-h-96 space-y-1.5 overflow-y-auto font-mono text-xs">
          {#each history as h, i (i)}
            <div class="border-surface-700/50 rounded border p-2 {h.failed ? 'border-error-500/50' : ''}">
              <div class="flex items-center gap-2">
                <span class="text-muted shrink-0">{h.at}</span>
                <span class="text-primary-200 flex-1 break-all">{h.command}</span>
                <button type="button" onclick={() => reuse(h.command)} disabled={!canManage} class="btn btn-ghost btn-sm">use again</button>
              </div>
              <pre class="code-pane mt-1.5 {h.failed ? 'text-error-300' : ''}">{h.output}</pre>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>

  <div class="card space-y-3 text-sm leading-relaxed self-start xl:sticky xl:top-0">
    <h2 class="card-header mb-0! flex items-center gap-2"><Zap size={14} class="text-primary-300" /> RCON</h2>
    {#if rcon}
      <div class="well space-y-1.5 p-3 text-sm">
        <p class="flex justify-between"><span class="text-muted">Status</span>
          {#if rcon.enabled}<span class="text-success-300">enabled</span>{:else}<span class="text-error-300">disabled</span>{/if}</p>
        <p class="flex justify-between"><span class="text-muted">Port</span><span class="font-mono">{rcon.port}</span></p>
        <p class="flex justify-between"><span class="text-muted">Password</span><span>{rcon.password_set ? 'set' : 'missing'}</span></p>
      </div>
      {#if rcon.base64}<p class="hint">The mod expects base64-encoded commands (<code>RCONbase64</code>); the panel encodes them.</p>{/if}
    {/if}
    <ul class="text-surface-200 list-disc space-y-1.5 pl-5">
      <li>RCON is a full admin channel: the mod's <code>adminCheats</code> list does not hold it back. That is why this needs <code>MODS_MANAGE</code>.</li>
      <li>Nobody is standing in the world over RCON: <code>/getpos</code>, <code>/tp</code> and <code>/spawnpal</code> need a UserId or coordinates.</li>
      <li><code>/reloadcfg</code> re-reads <code>Config.json</code>, the whitelist and the ban data without a restart.</li>
      <li><code>/getrconcmds</code> lists every command this build accepts over RCON.</li>
    </ul>
  </div>
</div>

<ConfirmDialog open={pending !== null} title="Run a destructive command?" variant="danger" confirmText="Run it"
               message={pending ? `${pending} — this removes player or world data for good.` : ''}
               onconfirm={() => { if (pending) { const c = pending; pending = null; void run(c); } }}
               oncancel={() => (pending = null)} />
