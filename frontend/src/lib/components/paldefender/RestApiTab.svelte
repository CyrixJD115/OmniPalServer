<script lang="ts">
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
  import { Copy, Plus, Save, Send, Trash2 } from '@lucide/svelte';

  let { onchanged }: { onchanged?: () => void } = $props();

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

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

  async function load() {
    try {
      rest = await pd.rest();
      enabled = rest.enabled;
      port = rest.port;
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
      await load();
      onchanged?.();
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
    try {
      addToast((await pd.deleteToken(name)).message, 'success', 7000);
      await load();
    } catch (e: any) { addToast(`Delete failed: ${e.message}`, 'error'); }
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

<div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
  <div class="space-y-4 lg:col-span-2">
    <div class="card space-y-4">
      <div class="flex items-center justify-between">
        <h2 class="card-header !mb-0">REST API</h2>
        <label class="flex items-center gap-2 text-xs cursor-pointer select-none">
          <input type="checkbox" bind:checked={enabled} disabled={!canManage || busy} class="accent-pal-500" />
          <span class="uppercase tracking-wider font-semibold {enabled ? 'text-teal-300' : 'text-deep-300'}">{enabled ? 'Enabled' : 'Disabled'}</span>
        </label>
      </div>
      <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs">
        <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1">Port</span>
          <input type="number" min="1" max="65535" bind:value={port} disabled={!canManage || busy} class="input w-full text-xs py-1.5 font-mono" /></label>
        <div class="sm:col-span-2 text-deep-400 leading-relaxed self-end pb-1" title="RESTConfig.json as the mod wrote it">
          Default 17993. It must not be the game's own REST port: the game's HTTP server owns that one and the mod would serve nothing there.
        </div>
      </div>
      {#if dirty}
        <p class="text-[11px] text-yellow-300">Restart the server after saving: the mod reads <code class="font-mono">RESTConfig.json</code> when it boots.</p>
      {/if}
      {#if canManage}
        <div class="flex items-center gap-3">
          <button onclick={save} disabled={busy || !dirty} class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Save size={12} /> Save</button>
          {#if dirty}<span class="text-[10px] text-yellow-300 uppercase tracking-wider">Unsaved changes</span>{/if}
        </div>
      {:else}
        <p class="text-[11px] text-deep-400">Read-only: you need MODS_MANAGE to change the REST API.</p>
      {/if}
    </div>

    <div class="card space-y-3">
      <div class="flex items-center justify-between">
        <h2 class="card-header !mb-0">Tokens</h2>
        <span class="text-[10px] text-deep-400">{rest?.tokens.length ?? 0} token files · <code class="font-mono">RESTAPI/Tokens/*.json</code></span>
      </div>
      {#if secret}
        <div class="border border-teal-600/50 bg-teal-900/20 p-3 text-xs space-y-2">
          <p class="text-teal-200 font-semibold">Token "{secret.name}" was created — copy it now, it is not shown again.</p>
          <div class="flex items-center gap-2">
            <code class="font-mono break-all text-strong flex-1">{secret.token}</code>
            <button onclick={() => copy(secret!.token)} class="btn-ghost p-1.5" title="Copy"><Copy size={13} /></button>
          </div>
          <p class="text-deep-400">The server loads tokens at boot: restart it (or call <code class="font-mono">ReloadConfig</code>) before using it.</p>
          <button onclick={() => (secret = null)} class="btn-ghost text-[10px] uppercase tracking-wider">I have copied it</button>
        </div>
      {/if}
      <div class="divide-y divide-deep-700/30">
        {#each tokenRows as { token: t, key } (key)}
          <div class="flex items-center gap-3 py-2 text-xs">
            <span class="min-w-0 flex-1">
              <span class="font-medium text-strong">{t.name}{#if t.example}<span class="ml-2 px-1.5 py-0.5 border border-deep-600/40 text-[10px] uppercase tracking-wider text-deep-400" title="The mod generates this file and ignores it">example</span>{/if}</span>
              <span class="block text-[10px] text-deep-400 font-mono break-all">{perms(t.permissions) || 'no permissions'}</span>
            </span>
            {#if canManage && !t.example}
              <button onclick={() => (deleting = t.name)} class="btn-ghost p-1.5 text-red-300" title="Delete token"><Trash2 size={13} /></button>
            {/if}
          </div>
        {:else}
          <p class="text-deep-400 text-center py-4">No tokens yet.</p>
        {/each}
      </div>
      {#if canManage}
        <div class="border-t border-deep-700/40 pt-3 space-y-2 text-xs">
          <p class="text-[10px] uppercase tracking-wider text-deep-400">New token</p>
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <label class="block"><span class="block text-deep-400 mb-1">Name (optional)</span>
              <input type="text" bind:value={newName} placeholder="OmniPalServer" maxlength="64" class="input w-full text-xs py-1.5 font-mono" /></label>
            <div class="sm:col-span-2">
              <span class="block text-deep-400 mb-1">Permissions</span>
              <div class="max-h-28 overflow-y-auto border border-deep-600/40 p-2 space-y-1">
                {#each PD_PERMISSIONS as p (p)}
                  <label class="flex items-center gap-2 cursor-pointer font-mono text-[11px] {p === 'REST.*' ? 'text-pal-300' : 'text-deep-200'}">
                    <input type="checkbox" checked={newPerms.includes(p)} onchange={() => togglePerm(p)} class="accent-pal-500" />
                    {p}
                  </label>
                {/each}
              </div>
            </div>
          </div>
          <button onclick={create} disabled={busy || newPerms.length === 0} class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Plus size={12} /> Create token</button>
        </div>
      {/if}
    </div>

    <div class="card space-y-3">
      <h2 class="card-header !mb-0">Send a request</h2>
      <p class="text-[11px] text-deep-400">Any PalDefender route, forwarded as-is. Your own permissions apply: a route you may not use is refused here too.</p>
      <div class="flex flex-wrap gap-2 text-xs">
        <select bind:value={rawMethod} class="input text-xs py-1.5 w-24 font-mono">
          <option value="GET">GET</option><option value="POST">POST</option>
        </select>
        <input type="text" bind:value={rawRoute} class="input text-xs py-1.5 flex-1 min-w-40 font-mono" placeholder="players · kick/<UserId> · Broadcast" spellcheck="false" />
        <button onclick={sendRaw} disabled={busy} class="btn-secondary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Send size={12} /> Send</button>
      </div>
      {#if rawMethod === 'POST'}
        <textarea bind:value={rawBody} rows="3" class="input w-full text-xs py-1.5 font-mono" spellcheck="false" aria-label="JSON body"></textarea>
      {/if}
      {#if rawOut}
        <pre class="font-mono text-[11px] leading-5 whitespace-pre-wrap break-all max-h-72 overflow-auto p-3 border border-deep-600/40 bg-black/40 {rawOut.ok ? 'text-deep-200' : 'text-red-300'}">{rawOut.text}</pre>
      {/if}
    </div>
  </div>

  <div class="space-y-4">
    <RestTestCard onok={load} />
    <div class="card text-xs space-y-2 text-deep-300 leading-relaxed">
      <h2 class="card-header">Good to know</h2>
      <p>Every token file in <code class="font-mono">RESTAPI/Tokens/</code> is a live token, except the mod's own <code class="font-mono">TokenExample.json</code>. Tokens are passwords: one per person or service.</p>
      <p>The panel calls the API with its own <code class="font-mono">OmniPalServer</code> token when that exists, otherwise with the first token that carries the permission a route needs.</p>
      <p>PalDefender answers <b>404</b> for a disabled API, a wrong port and a bad token alike. The connection test above tells them apart.</p>
    </div>
  </div>
</div>

<ConfirmDialog open={deleting !== null} title="Delete token" variant="danger"
               message={`Delete token "${deleting ?? ''}"? Anything using it stops working once the server reloads its tokens.`}
               confirmText="Delete" onconfirm={() => deleting && remove(deleting)} oncancel={() => (deleting = null)} />
