<script lang="ts">
  /**
   * Personal API keys. Keys authenticate on the panel's existing URL and
   * port — no extra listener — with two headers:
   *   X-API-User: <username>
   *   X-API-Key:  op_…
   * A key acts with its owner's permissions (read-only keys: GET only), the
   * plaintext is shown exactly once, and keys can't manage keys.
   */
  import { onMount } from 'svelte';
  import { API_BASE, api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { currentUser, userPermissions } from '$stores/auth';
  import { activeInstance } from '$stores/instances';
  import type { ApiKeyRecord } from '$types/index';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import { KeyRound, Copy, Plus, Trash2, Eye, BookOpen } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';

  let keys = $state<ApiKeyRecord[]>([]);
  let loading = $state(true);
  let showAll = $state(false);
  let name = $state('');
  let scope = $state<'full' | 'read_only'>('read_only');
  let expiresDays = $state(30);
  let busy = $state(false);
  let created = $state<{ key: string; record: ApiKeyRecord } | null>(null);
  let revokeTarget = $state<ApiKeyRecord | null>(null);

  const canSeeAll = $derived($userPermissions.includes('USERS_EDIT'));
  const username = $derived(($currentUser?.username as string | undefined) ?? 'Admin');
  const origin = typeof window !== 'undefined' ? window.location.origin : 'http://localhost:17754';
  const baseUrl = `${origin}${API_BASE}`;
  const instanceId = $derived($activeInstance?.id ?? '');

  const curlExample = $derived(`curl -fsS "${baseUrl}/server/status" \\\n  -H "Authorization: Bearer $OP_TOKEN" \\\n  -H "X-Instance: ${instanceId || '<instance-id>'}"`);

  let loadId = 0;
  async function load() {
    const mine = ++loadId;
    loading = true;
    try {
      const list = await api.listApiKeys(showAll && canSeeAll);
      if (mine === loadId) keys = list;
    } catch (e: any) {
      addToast(`Could not load API keys: ${e.message}`, 'error');
    }
    if (mine === loadId) loading = false;
  }

  async function create() {
    if (!name.trim() || busy) return;
    busy = true;
    try {
      created = await api.createApiKey({
        name: name.trim(),
        scope,
        expires_days: expiresDays || undefined,
      });
      name = '';
      addToast('API key created — copy it now, it will not be shown again', 'success');
      await load();
    } catch (e: any) {
      addToast(`Create failed: ${e.message}`, 'error');
    }
    busy = false;
  }

  async function revoke() {
    const target = revokeTarget;
    revokeTarget = null;
    if (!target) return;
    try {
      await api.revokeApiKey(target.id);
      if (created?.record.id === target.id) created = null;
      addToast(`Revoked '${target.name}'`, 'success');
      await load();
    } catch (e: any) {
      addToast(`Revoke failed: ${e.message}`, 'error');
    }
  }

  function copy(text: string, what = 'Copied') {
    if (!navigator.clipboard) { addToast('Select and copy manually', 'info'); return; }
    navigator.clipboard.writeText(text).then(
      () => addToast(what, 'success'),
      () => addToast('Clipboard unavailable — select and copy manually', 'error'),
    );
  }

  function when(iso: string): string {
    if (!iso) return '—';
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? iso : d.toLocaleString();
  }

  onMount(load);
</script>

<div class="card space-y-5">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <h2 class="card-header mb-0! flex items-center gap-2"><KeyRound size={14} /> API keys</h2>
    <a href="/api-docs" target="_blank" rel="noopener" class="text-primary-400 hover:text-primary-200 flex items-center gap-1.5 text-xs underline-offset-2 hover:underline">
      <BookOpen size={12} /> API reference
    </a>
  </div>

  <!-- Where to call -->
  <div class="well space-y-2.5 p-4 text-sm">
    <div class="flex items-center justify-between gap-2">
      <span class="form-label mb-0!">Base URL — the same address and port as this panel</span>
      <button type="button" onclick={() => copy(baseUrl, 'Base URL copied')} class="btn btn-ghost btn-icon" title="Copy base URL"><Copy size={13} /></button>
    </div>
    <code class="text-surface-50 block break-all font-mono">{baseUrl}</code>
    <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 pt-1 font-mono text-xs">
      <dt class="text-muted">X-API-User</dt><dd class="text-surface-50">{username}</dd>
      <dt class="text-muted">X-API-Key</dt><dd class="text-surface-50">op_…</dd>
      <dt class="text-muted">X-Instance</dt><dd class="text-surface-200 truncate">{instanceId} <span class="text-muted">(optional — picks the server)</span></dd>
    </dl>
    <p class="hint">
      <code>Authorization: Bearer op_…</code> works too. For WebSockets, use a full key to call
      <code>POST /auth/download-token</code> with your key and pass the result as <code>?dt=</code>.
    </p>
  </div>

  <details class="well p-4 text-sm">
    <summary class="cursor-pointer font-medium">Connect an AI agent or script</summary>
    <div class="mt-3 space-y-3">
      <p>Set <code>OP_URL</code> to <code class="break-all">{origin}</code> and put the key in the agent’s secret store as <code>OP_TOKEN</code>.</p>
      <p>Start with a read-only key for status, logs and ID lookup. Previews use POST and require full access. Full keys inherit your permissions on every server you can access.</p>
      <div class="flex flex-wrap gap-3 text-primary-300">
        <a class="underline" href="/skills/omnipal/SKILL.md" download="SKILL.md">Download agent skill</a>
        <a class="underline" href="/skills/omnipal/scripts/omnipal_mcp.py" download="omnipal_mcp.py">Download MCP server</a>
        <a class="underline" href="/openapi.json" target="_blank" rel="noopener">OpenAPI</a>
      </div>
      <p class="hint">Place SKILL.md in an omnipal skill folder. For optional MCP inspection tools, use <code>uv run /path/to/omnipal_mcp.py</code> with the same environment.</p>
      <pre class="code-pane">{curlExample}</pre>
      <button type="button" onclick={() => copy(curlExample, 'Example copied')} class="btn btn-neutral btn-sm gap-2"><Copy size={12} /> Copy status check</button>
    </div>
  </details>

  <!-- Freshly created key (shown once) -->
  {#if created}
    <div class="callout callout-success !flex-col !items-stretch gap-2">
      <p class="flex items-center gap-1.5 font-semibold">
        <Eye size={13} /> New key "{created.record.name}" — copy it now, it is never shown again
      </p>
      <div class="flex items-center gap-2">
        <code class="code-pane flex-1 select-all">{created.key}</code>
        <button type="button" onclick={() => copy(created!.key, 'API key copied')} class="btn btn-primary btn-sm shrink-0 gap-1.5"><Copy size={12} /> Copy</button>
      </div>
      <pre class="code-pane">{curlExample}</pre>
      <div class="flex items-center justify-between">
        <button type="button" onclick={() => copy(curlExample, 'curl example copied')} class="text-primary-400 hover:underline text-xs">copy curl example</button>
        <button type="button" onclick={() => (created = null)} class="btn btn-ghost btn-sm">I saved it — hide</button>
      </div>
    </div>
  {/if}

  <!-- Create -->
  <form class="flex flex-wrap items-start gap-3" onsubmit={(e) => { e.preventDefault(); void create(); }}>
    <Field label="Name" class="min-w-40 flex-1">
      <input required bind:value={name} maxlength="64" placeholder="discord-bot, uptime-check" class="input" />
    </Field>
    <Field label="Access">
      <select bind:value={scope} class="input w-44">
        <option value="full">Full (your permissions)</option>
        <option value="read_only">Read-only (GET)</option>
      </select>
    </Field>
    <Field label="Expires">
      <select bind:value={expiresDays} class="input w-36">
        <option value={0}>Never</option>
        <option value={30}>30 days</option>
        <option value={90}>90 days</option>
        <option value={365}>1 year</option>
      </select>
    </Field>
    <button type="submit" disabled={busy || !name.trim()} class="btn btn-primary shrink-0 gap-1.5">
      <Plus size={13} /> {busy ? 'Creating…' : 'Create key'}
    </button>
  </form>

  <!-- List -->
  <div class="space-y-2">
    <div class="flex items-center justify-between">
      <span class="form-label mb-0!">{keys.length} key{keys.length === 1 ? '' : 's'}</span>
      {#if canSeeAll}
        <label class="text-muted flex cursor-pointer items-center gap-2 text-xs">
          <input type="checkbox" bind:checked={showAll} onchange={load} /> all accounts
        </label>
      {/if}
    </div>
    {#if loading}
      <div class="bg-surface-900/40 h-16 animate-pulse rounded"></div>
    {:else if keys.length === 0}
      <p class="text-muted py-4 text-center text-sm">No API keys yet.</p>
    {:else}
      <ul class="border-surface-700/50 divide-surface-700/50 divide-y rounded border">
        {#each keys as key (key.id)}
          <li class="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
            <div class="min-w-0 space-y-0.5">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-surface-50 text-sm font-semibold">{key.name}</span>
                <span class="text-muted font-mono text-xs">{key.prefix}…</span>
                <span class="chip {key.scope === 'full' ? 'chip-primary' : 'chip-success'}">{key.scope === 'full' ? 'full' : 'read-only'}</span>
                {#if key.expired}<span class="chip chip-error">expired</span>{/if}
                {#if showAll}<span class="text-muted text-xs">· {key.user}</span>{/if}
              </div>
              <div class="text-muted text-xs">
                created {when(key.created_at)} · last used {when(key.last_used)}{key.last_ip ? ` from ${key.last_ip}` : ''}
                {#if key.expires_at} · expires {when(key.expires_at)}{/if}
              </div>
            </div>
            <button type="button" onclick={() => (revokeTarget = key)} class="btn btn-ghost btn-sm text-error-300 gap-1" title="Revoke">
              <Trash2 size={12} /> Revoke
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
  <p class="hint">
    Keys act with the permissions of the account that owns them — never more — and stop working when that
    account is deleted. Only a hash is stored. Keys cannot create, list, or revoke other keys.
  </p>
</div>

<ConfirmDialog
  open={revokeTarget !== null}
  title="Revoke API key"
  message={revokeTarget ? `Revoke "${revokeTarget.name}" (${revokeTarget.prefix}…)? Anything using it stops working immediately.` : ''}
  confirmText="Revoke"
  onconfirm={revoke}
  oncancel={() => (revokeTarget = null)}
/>
