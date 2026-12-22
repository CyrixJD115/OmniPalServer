<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirty);
  /**
   * PalDefender's REST API: switch it on, pick its port, manage the bearer
   * tokens, and reach any route by hand. The mod reads this configuration
   * only when the server starts, so every change here needs a restart.
   */
  import { PD_PERMISSIONS, pd, type PdRestStatus } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { uniqueKeys } from '$lib/keys';
  import { addToast } from '$stores/toast';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import RestTestCard from './RestTestCard.svelte';
  import Switch from '$components/ui/Switch.svelte';
  import Field from '$components/ui/Field.svelte';
  import { Copy, Plus, Save, Send, Trash2, PlugZap, KeyRound } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import JsonView from './JsonView.svelte';


  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
  let rest = $state<PdRestStatus | null>(null);
  let enabled = $state(false);
  let port = $state(17993);
  let secret = $state<{ name: string; token: string } | null>(null);
  let newName = $state('');
  let newPerms = $state<string[]>(['REST.*']);
  let deleting = $state<string | null>(null);
  let busy = $state(false);

  // The by-hand request: every route, including ones no form covers.
  let rawMethod = $state<'GET' | 'POST'>('GET');
  let rawRoute = $state('players');
  let rawBody = $state('{}');
  let rawOut = $state<{ ok: boolean; text: string } | null>(null);

  async function load(reset = false) {
    try {
      const next = await pd.rest();
      if (reset || !dirty) {
        enabled = next.enabled;
        port = next.port;
      }
      rest = next;
      overview.update(o => o && ({ ...o, rest: {
        exists: next.exists, enabled: next.enabled, port: next.port, tokens: next.tokens.length,
      }}));
    } catch (e: any) {
      addToast(e.message, 'error');
    }
  }
  $effect(() => { void load(); });

  const dirty = $derived(!!rest && (enabled !== rest.enabled || port !== rest.port));

  // Token files are keyed by name, which is the file's stem: a.json and
  // a.JSON are two tokens with one name between them.
  const tokenRows = $derived.by(() => {
    const list = rest?.tokens ?? [];
    const keys = uniqueKeys(list, (t) => t.name);
    return list.map((token, i) => ({ token, key: keys[i] }));
  });

  async function save() {
    busy = true;
    try {
      const r = await pd.saveRest({ enabled, port });
      addToast(r.message, 'success', 7000);
      await load(true);
    } catch (e: any) { addToast(`Save failed: ${e.message}`, 'error'); }
    busy = false;
  }

  function togglePerm(p: string) {
    newPerms = newPerms.includes(p) ? newPerms.filter((x) => x !== p) : [...newPerms, p];
  }

  async function create() {
    busy = true;
    try {
      const r = await pd.createToken({ name: newName.trim() || undefined, permissions: newPerms });
      secret = { name: r.token.name, token: r.token.token };
      addToast(r.message, 'success', 9000);
      newName = '';
      newPerms = ['REST.*'];
      await load();
    } catch (e: any) { addToast(`Could not create the token: ${e.message}`, 'error'); }
    busy = false;
  }

  async function remove(name: string) {
    deleting = null;
    busy = true;
    try {
      addToast((await pd.deleteToken(name)).message, 'success', 7000);
      if (secret?.name === name) secret = null;
      await load();
    } catch (e: any) { addToast(`Delete failed: ${e.message}`, 'error'); }
    finally { busy = false; }
  }

  async function sendRaw() {
    busy = true;
    rawOut = null;
    try {
      const body = rawMethod === 'POST' ? JSON.parse(rawBody) : undefined;
      const result = await pd.call<unknown>(rawMethod, rawRoute.trim(), body);
      rawOut = { ok: true, text: JSON.stringify(result, null, 2) };
    } catch (e: any) {
      rawOut = { ok: false, text: e.message };
    }
    busy = false;
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      addToast('Copied', 'info', 2000);
    } catch { addToast('Clipboard unavailable — select and copy the text', 'info'); }
  }

  const perms = (list: string[]) => list.join(', ');
</script>


<div class="grid grid-cols-1 gap-4 xl:grid-cols-3">
  <div class="space-y-4 xl:col-span-2">
    <div class="card space-y-4">
      <div class="flex items-center justify-between gap-3">
        <h2 class="card-header mb-0! flex items-center gap-2"><PlugZap size={14} class="text-primary-300" /> API</h2>
        <Switch checked={enabled} disabled={!canManage || busy} name="REST API enabled" onchange={(v) => (enabled = v)} />
      </div>
      <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-3">
        <Field label="Port" hint="Default 17993.">
          <input type="number" min="1" max="65535" bind:value={port} disabled={!canManage || busy} class="input font-mono" />
        </Field>
        <p class="hint sm:col-span-2 self-end pb-1" title="RESTConfig.json as the mod wrote it">
          It must not be the game's own REST port: the game's HTTP server owns that one and the mod would serve nothing there.
        </p>
      </div>
      {#if dirty}
        <Callout tone="warning">Restart the server after saving: the mod reads <code>RESTConfig.json</code> when it boots.</Callout>
      {/if}
      {#if canManage}
        <button type="button" onclick={save} disabled={busy || !dirty || !Number.isInteger(port) || port < 1 || port > 65535} class="btn btn-primary gap-2"><Save size={13} /> Save</button>
      {:else}
        <p class="hint">Read-only: you need <code>MODS_MANAGE</code> to change the REST API.</p>
      {/if}
    </div>

    <div class="card space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="card-header mb-0! flex items-center gap-2"><KeyRound size={14} /> Tokens</h2>
        <span class="hint font-mono">{rest?.tokens.length ?? 0} token files · RESTAPI/Tokens/*.json</span>
      </div>
      {#if secret}
        <div class="callout callout-success flex-col! items-stretch! gap-2">
          <p class="font-semibold">Token "{secret.name}" was created — copy it now, it is not shown again.</p>
          <div class="flex items-center gap-2">
            <code class="code-pane flex-1 select-all">{secret.token}</code>
            <button type="button" onclick={() => copy(secret!.token)} class="btn btn-primary btn-sm shrink-0 gap-1.5"><Copy size={12} /> Copy</button>
          </div>
          <p class="text-xs">The server loads tokens at boot: restart it (or call <code>ReloadConfig</code>) before using it.</p>
          <button type="button" onclick={() => (secret = null)} class="btn btn-ghost btn-sm self-start">I have copied it</button>
        </div>
      {/if}
      <div class="border-surface-700/50 divide-surface-700/50 divide-y rounded border">
        {#each tokenRows as { token: t, key } (key)}
          <div class="flex items-center gap-3 px-3 py-2 text-sm">
            <span class="min-w-0 flex-1">
              <span class="text-surface-50 font-medium">{t.name}{#if t.example}<span class="chip chip-neutral ml-2" title="The mod generates this file and ignores it">example</span>{/if}</span>
              <span class="text-muted block font-mono text-xs break-all">{perms(t.permissions) || 'no permissions'}</span>
            </span>
            {#if canManage && !t.example}
              <button type="button" onclick={() => (deleting = t.name)} class="btn btn-ghost btn-icon text-error-300" title="Delete token"><Trash2 size={13} /></button>
            {/if}
          </div>
        {:else}
          <p class="text-muted py-4 text-center text-sm">No tokens yet.</p>
        {/each}
      </div>
      {#if canManage}
        <div class="well space-y-3 p-4">
          <p class="form-label mb-0!">New token</p>
          <div class="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-3">
            <Field label="Name" optional>
              <input type="text" bind:value={newName} placeholder="OmniPalServer" maxlength="64" class="input font-mono" />
            </Field>
            <div class="sm:col-span-2">
              <span class="form-label">Permissions</span>
              <div class="border-surface-700/50 max-h-36 space-y-1 overflow-y-auto rounded border p-2">
                {#each PD_PERMISSIONS as p (p)}
                  <label class="flex cursor-pointer items-center gap-2 font-mono text-xs {p === 'REST.*' ? 'text-primary-200' : 'text-surface-100'}">
                    <input type="checkbox" checked={newPerms.includes(p)} onchange={() => togglePerm(p)} />
                    {p}
                  </label>
                {/each}
              </div>
            </div>
          </div>
          <button type="button" onclick={create} disabled={busy || newPerms.length === 0} class="btn btn-primary gap-2"><Plus size={13} /> Create token</button>
        </div>
      {/if}
    </div>

    <div class="card space-y-4">
      <h2 class="card-header mb-0! flex items-center gap-2"><Send size={14} /> Send a request</h2>
      <p class="hint">Any PalDefender route, forwarded as-is. Your own permissions apply: a route you may not use is refused here too.</p>
      <div class="flex flex-wrap gap-2">
        <select bind:value={rawMethod} class="input w-28 font-mono" aria-label="Method">
          <option value="GET">GET</option><option value="POST">POST</option>
        </select>
        <input type="text" bind:value={rawRoute} class="input min-w-60 flex-1 font-mono" placeholder="players · kick/<UserId> · Broadcast" spellcheck="false" aria-label="Route" />
        <button type="button" onclick={sendRaw} disabled={busy} class="btn btn-neutral gap-2"><Send size={13} /> Send</button>
      </div>
      {#if rawMethod === 'POST'}
        <textarea bind:value={rawBody} rows="3" class="input font-mono" spellcheck="false" aria-label="JSON body"></textarea>
      {/if}
      {#if rawOut}
        <pre class="code-pane max-h-72 {rawOut.ok ? '' : 'text-error-300'}">{rawOut.text}</pre>
      {/if}
    </div>
  </div>

  <div class="space-y-4">
    {#if rest}{#key rest}<RestTestCard />{/key}{/if}
    <div class="card text-sm leading-relaxed">
      <h2 class="card-header">Good to know</h2>
      <ul class="text-surface-200 list-disc space-y-1.5 pl-5">
        <li>Every token file in <code>RESTAPI/Tokens/</code> is a live token, except the mod's own <code>TokenExample.json</code>. Tokens are passwords: one per person or service.</li>
        <li>The panel calls the API with its own <code>OmniPalServer</code> token when that exists, otherwise with the first token that carries the permission a route needs.</li>
        <li>PalDefender answers <b>404</b> for a disabled API, a wrong port and a bad token alike. The connection test tells them apart.</li>
      </ul>
    </div>
  </div>
</div>

<ConfirmDialog open={deleting !== null} title="Delete token" variant="danger"
               message={`Delete token "${deleting ?? ''}"? Anything using it stops working once the server reloads its tokens.`}
               confirmText="Delete" onconfirm={() => deleting && remove(deleting)} oncancel={() => (deleting = null)} />
