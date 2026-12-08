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
  import { Send, TerminalSquare, Zap } from '@lucide/svelte';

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
  <div class="card text-xs text-deep-400 flex items-center gap-2"><Zap size={14} /> Read-only: you need MODS_MANAGE on this instance to send commands.</div>
{/if}

{#if rcon && !rcon.enabled}
  <div class="card border-l-4 border-yellow-500 text-xs space-y-2 text-deep-200">
    <p><b class="text-strong">RCON is switched off for this server.</b> PalDefender's commands travel over the game's RCON port, so nothing can be sent until it is on.</p>
    <div class="flex flex-wrap items-center gap-3">
      {#if canManage}
        <button onclick={enableRcon} disabled={busy} class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Zap size={12} /> Enable RCON</button>
      {/if}
      <span class="text-deep-400">Sets <code class="font-mono">RCONEnabled=True</code> in the world settings; restart the server to apply.</span>
    </div>
  </div>
{/if}

<div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
  <div class="space-y-4 lg:col-span-2">
    <div class="card space-y-3">
      <h2 class="card-header flex items-center gap-2"><TerminalSquare size={13} class="text-pal-400" /> Build a command</h2>
      <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
        <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1">Section</span>
          <select bind:value={category} class="input w-full text-xs py-1.5"
                  onchange={() => { commandName = inCategory[0].name; pick(); }}>
            {#each PD_CATEGORIES as c (c)}<option value={c}>{c}</option>{/each}
          </select></label>
        <label class="block sm:col-span-2"><span class="block text-deep-400 uppercase tracking-wider mb-1">Command</span>
          <select bind:value={commandName} class="input w-full text-xs py-1.5 font-mono" onchange={pick}>
            {#each inCategory as c (c.name)}<option value={c.name}>{c.name}{c.rcon ? '' : ' (chat only)'}</option>{/each}
          </select></label>
      </div>

      {#if command}
        <div class="text-xs space-y-1 border border-deep-600/40 bg-deep-900/40 p-3">
          <p class="font-mono text-pal-300 break-all">{command.syntax}</p>
          <p class="text-deep-300">{command.summary}</p>
          {#if !command.rcon}
            <p class="text-yellow-300">The wiki does not list this command for RCON — it may only work typed in in-game chat.</p>
          {/if}
          {#if command.multi}
            <p class="text-deep-400">This command has several forms; complete the command line below.</p>
          {/if}
        </div>

        {#if command && !command.multi && command.args.length > 0}
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
            {#each command.args as arg, i (i)}
              <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1 font-mono">{arg}</span>
                <input type="text" bind:value={values[i]} class="input w-full text-xs py-1.5 font-mono" spellcheck="false" disabled={!canManage} /></label>
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    <div class="card space-y-3">
      <h2 class="card-header">Command line</h2>
      <div class="flex flex-wrap gap-2 text-xs">
        <input type="text" bind:value={line} placeholder="/getpos steam_7656…" class="input text-xs py-1.5 flex-1 min-w-48 font-mono" spellcheck="false"
               disabled={!canManage} onkeydown={(e) => { if (e.key === 'Enter') submit(line); }} aria-label="Command" />
        <button onclick={() => submit(line)} disabled={busy || !canManage || !line.trim()}
                class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Send size={12} /> Run</button>
      </div>
      {#if rcon && !rcon.password_set}
        <p class="text-[11px] text-yellow-300">No admin password is set in the world settings; RCON refuses every command without one.</p>
      {/if}
      {#if !$isServerRunning}
        <p class="text-[11px] text-yellow-300">The server is not running; commands need a running server.</p>
      {/if}
      <p class="text-[11px] text-deep-400">
        PalDefender has no <code class="font-mono">/save</code>, <code class="font-mono">/shutdown</code> or <code class="font-mono">/info</code> — use the panel's own server controls for those.
      </p>
    </div>

    <div class="card">
      <h2 class="card-header">History</h2>
      {#if history.length === 0}
        <p class="text-deep-400 text-center py-4 text-xs">No commands sent yet.</p>
      {:else}
        <div class="space-y-1 font-mono text-[11px] max-h-80 overflow-y-auto">
          {#each history as h, i (i)}
            <div class="p-2 border border-deep-700/40 {h.failed ? 'border-red-600/40' : ''}">
              <div class="flex items-center gap-2">
                <span class="text-deep-400 shrink-0">{h.at}</span>
                <span class="text-pal-300 flex-1 break-all">{h.command}</span>
                <button onclick={() => reuse(h.command)} disabled={!canManage} class="btn-ghost text-[10px] text-deep-400 hover:text-strong disabled:opacity-40">use again</button>
              </div>
              <pre class="mt-1 whitespace-pre-wrap break-all {h.failed ? 'text-red-300' : 'text-deep-200'}">{h.output}</pre>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>

  <div class="card text-xs space-y-2 text-deep-300 leading-relaxed self-start">
    <h2 class="card-header">RCON</h2>
    {#if rcon}
      <p>
        <span class="text-deep-400">Status:</span>
        {#if rcon.enabled}<span class="text-teal-300">enabled</span>{:else}<span class="text-red-300">disabled</span>{/if}
        · port <code class="font-mono">{rcon.port}</code>
        · password {rcon.password_set ? 'set' : 'missing'}
      </p>
      {#if rcon.base64}<p>The mod expects base64-encoded commands (<code class="font-mono">RCONbase64</code>); the panel encodes them.</p>{/if}
    {/if}
    <p>RCON is a full admin channel: the mod's <code class="font-mono">adminCheats</code> list does not hold it back. That is why this needs MODS_MANAGE.</p>
    <p>Nobody is standing in the world over RCON: <code class="font-mono">/getpos</code>, <code class="font-mono">/tp</code> and <code class="font-mono">/spawnpal</code> need a UserId or coordinates.</p>
    <p><code class="font-mono">/reloadcfg</code> re-reads <code class="font-mono">Config.json</code>, the whitelist and the ban data without a restart.</p>
    <p><code class="font-mono">/getrconcmds</code> lists every command this build accepts over RCON.</p>
  </div>
</div>

<ConfirmDialog open={pending !== null} title="Run a destructive command?" variant="danger" confirmText="Run it"
               message={pending ? `${pending} — this removes player or world data for good.` : ''}
               onconfirm={() => { if (pending) { const c = pending; pending = null; void run(c); } }}
               oncancel={() => (pending = null)} />
