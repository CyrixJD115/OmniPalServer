<script lang="ts">
  /**
   * PalDefender's own settings (`Config.json`), grouped as its wiki groups
   * them. The mod parses each key in exactly one shape, so every editor
   * keeps the value's type; unknown keys are edited as raw JSON.
   */
  import { CONFIG_GROUPS } from '$lib/paldefender/catalog';
  import { pd } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { RotateCw, Save } from '@lucide/svelte';

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  let saved = $state<Record<string, unknown> | null>(null);
  let draft = $state<Record<string, unknown>>({});
  let exists = $state(false);
  let loading = $state(true);
  let busy = $state(false);
  let openGroups = $state<Record<string, boolean>>({});

  async function load() {
    try {
      const r = await pd.config();
      saved = r.config;
      draft = structuredClone(r.config ?? {});
      exists = r.exists && r.config !== null;
    } catch (e: any) {
      addToast(e.message, 'error');
    }
    loading = false;
  }
  $effect(() => { void load(); });

  const WEBHOOKS = 'PalWebhooks';
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

  function get(key: string): unknown {
    if (key.startsWith(`${WEBHOOKS}.`)) {
      const box = draft[WEBHOOKS];
      return box && typeof box === 'object' ? (box as Record<string, unknown>)[key.slice(WEBHOOKS.length + 1)] : undefined;
    }
    return draft[key];
  }
  function set(key: string, value: unknown) {
    if (key.startsWith(`${WEBHOOKS}.`)) {
      const box = { ...(draft[WEBHOOKS] as Record<string, unknown> | undefined) };
      box[key.slice(WEBHOOKS.length + 1)] = value;
      draft[WEBHOOKS] = box;
    } else {
      draft[key] = value;
    }
  }
  /** The value as saved on disk (null when the key is new). */
  function original(key: string): unknown {
    if (!saved) return undefined;
    if (key.startsWith(`${WEBHOOKS}.`)) {
      const box = saved[WEBHOOKS];
      return box && typeof box === 'object' ? (box as Record<string, unknown>)[key.slice(WEBHOOKS.length + 1)] : undefined;
    }
    return saved[key];
  }
  const changed = (key: string) => !same(get(key), original(key));

  const groups = $derived(
    CONFIG_GROUPS.map((g) => ({ ...g, keys: g.keys.filter((k) => k.key !== 'version' && original(k.key) !== undefined) })).filter((g) => g.keys.length > 0),
  );
  const known = $derived(new Set(CONFIG_GROUPS.flatMap((g) => g.keys.map((k) => (k.key.includes('.') ? k.key.split('.')[0] : k.key)))));
  const otherKeys = $derived(Object.keys(draft).filter((k) => k !== 'version' && !known.has(k)));

  const dirtyKeys = $derived([
    ...groups.flatMap((g) => g.keys.map((k) => k.key)),
    ...otherKeys,
  ].filter((k) => changed(k)));

  async function save() {
    busy = true;
    try {
      const values: Record<string, unknown> = {};
      // Nested webhook keys go out as their whole object, as the file stores them.
      for (const key of dirtyKeys) {
        if (key.startsWith(`${WEBHOOKS}.`)) values[WEBHOOKS] = draft[WEBHOOKS];
        else values[key] = draft[key];
      }
      const r = await pd.saveConfig(values);
      addToast(r.message, 'success', 8000);
      saved = r.config;
      draft = structuredClone(r.config);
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

  function toggle(id: string) {
    openGroups = { ...openGroups, [id]: !openGroups[id] };
  }
  // The two everyday sections open by default; the rest start folded.
  const DEFAULT_OPEN = ['general_and_enforcement', 'rcon_and_logging'];
  const isOpen = (id: string) => openGroups[id] ?? DEFAULT_OPEN.includes(id);

  function linesOf(value: unknown): string {
    return Array.isArray(value) ? value.map(String).join('\n') : '';
  }
  function fromLines(text: string): string[] {
    return text.split('\n').map((l) => l.trim()).filter(Boolean);
  }
</script>

{#if loading}
  <div class="h-24 bg-deep-800/40 animate-pulse"></div>
{:else if !exists}
  <div class="card border-l-4 border-yellow-500 text-xs text-deep-200 space-y-2">
    <p><b class="text-strong">PalDefender has not written its settings yet.</b> The mod creates <code class="font-mono">PalDefender/Config.json</code> the first time the server starts with it loaded.</p>
    <p>Start the server once; its settings can then be edited here.</p>
  </div>
{:else}
  <div class="flex flex-wrap items-center justify-between gap-3">
    <p class="text-[11px] text-deep-400">
      <code class="font-mono">PalDefender/Config.json</code> · {groups.reduce((n, g) => n + g.keys.length, 0) + otherKeys.length} settings
      · {#if dirtyKeys.length}<span class="text-yellow-300">{dirtyKeys.length} unsaved</span>{:else}no changes{/if}
    </p>
    <div class="flex items-center gap-2">
      {#if canManage}
        <button onclick={reload} disabled={busy || !$isServerRunning} class="btn-ghost text-xs px-3 py-1.5 border border-deep-600/30 flex items-center gap-1.5 disabled:opacity-40"
                title="Ask the running mod to re-read its files (needs its REST API enabled)"><RotateCw size={12} /> Reload config</button>
        <button onclick={save} disabled={busy || dirtyKeys.length === 0} class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Save size={12} /> Save</button>
      {:else}
        <span class="text-[11px] text-deep-400">Read-only: you need MODS_MANAGE to change these.</span>
      {/if}
    </div>
  </div>

  <div class="space-y-3">
    {#each groups as group (group.id)}
      <div class="card !p-0">
        <button onclick={() => toggle(group.id)} class="w-full flex items-center justify-between text-left px-4 py-3" aria-expanded={isOpen(group.id)}>
          <span>
            <span class="card-header !mb-0">{group.label}</span>
            <span class="block text-[10px] text-deep-400 normal-case tracking-normal font-sans">{group.keys.length} settings{group.keys.some((k) => changed(k.key)) ? ' · unsaved changes' : ''}</span>
          </span>
          <span class="text-deep-400 text-xs">{isOpen(group.id) ? '−' : '+'}</span>
        </button>
        {#if isOpen(group.id)}
          <div class="divide-y divide-deep-700/20 border-t border-deep-700/40">
            {#each group.keys as k (k.key)}
              {@const value = get(k.key)}
              <div class="flex flex-wrap items-start gap-3 px-4 py-2 text-xs {k.legacy ? 'opacity-60' : ''}">
                <div class="min-w-0 flex-1 basis-64">
                  <p class="font-mono text-strong break-all">{k.key.replace(`${WEBHOOKS}.`, '')}</p>
                  <p class="text-deep-400">{k.description}</p>
                  {#if k.legacy}<p class="text-yellow-300">Inactive in current builds; generated for compatibility.</p>{/if}
                  <p class="text-[10px] text-deep-400 font-mono mt-0.5">{k.type} · default {k.fallback || '—'}</p>
                </div>
                <div class="w-full sm:w-64 shrink-0">
                  {#if k.type === 'bool'}
                    <input type="checkbox" checked={value === true} disabled={!canManage} onchange={(e) => set(k.key, e.currentTarget.checked)} class="accent-pal-500 w-4 h-4 mt-1" />
                  {:else if k.type === 'int' || k.type === 'float'}
                    <input type="number" step={k.type === 'float' ? 'any' : '1'} value={typeof value === 'number' ? value : ''} disabled={!canManage}
                           onchange={(e) => set(k.key, Number(e.currentTarget.value))} class="input w-full text-xs py-1.5 font-mono" />
                  {:else if k.type === 'string[]'}
                    <textarea rows="2" value={linesOf(value)} disabled={!canManage} onchange={(e) => set(k.key, fromLines(e.currentTarget.value))}
                              class="input w-full text-xs py-1.5 font-mono" spellcheck="false" placeholder="one entry per line"></textarea>
                  {:else}
                    <input type="text" value={typeof value === 'string' ? value : ''} disabled={!canManage} onchange={(e) => set(k.key, e.currentTarget.value)}
                           class="input w-full text-xs py-1.5 font-mono" spellcheck="false" />
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/each}

    {#if otherKeys.length > 0}
      <div class="card">
        <h2 class="card-header">Other keys in this file</h2>
        <p class="text-[11px] text-deep-400 mb-2">Not in the wiki's reference. Keep each value's type; PalDefender writes this file back itself.</p>
        <div class="space-y-2">
          {#each otherKeys as key (key)}
            {@const value = draft[key]}
            <div class="flex flex-wrap items-center gap-3 text-xs">
              <code class="font-mono text-strong w-56 break-all">{key}</code>
              <input type="text" value={JSON.stringify(value)} disabled={!canManage} spellcheck="false"
                     onchange={(e) => { try { set(key, JSON.parse(e.currentTarget.value)); } catch { addToast('Not valid JSON', 'error'); } }}
                     class="input flex-1 min-w-40 text-xs py-1.5 font-mono" />
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <p class="text-[10px] text-deep-400 leading-relaxed">
      Changes take effect after <code class="font-mono">/reloadcfg</code> or a restart. PalDefender writes this file back itself; its wiki advises
      stopping the server before editing, or reloading right after saving.
    </p>
  </div>
{/if}
