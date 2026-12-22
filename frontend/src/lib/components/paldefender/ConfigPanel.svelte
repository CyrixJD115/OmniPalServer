<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirtyKeys.length > 0 || invalid.length > 0);
  /**
   * PalDefender's own settings (`Config.json`), grouped as its wiki groups
   * them. The mod parses each key in exactly one shape, so every editor
   * keeps the value's type; unknown keys are edited as raw JSON. The MOTD
   * is left to its own page.
   */
  import { CONFIG_GROUPS } from '$lib/paldefender/catalog';
  import { pd } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { addToast } from '$stores/toast';
  import { RotateCw, Save, Settings2 } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import Switch from '$components/ui/Switch.svelte';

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
    CONFIG_GROUPS.map((g) => ({ ...g, keys: g.keys.filter((k) => k.key !== 'version' && k.key !== 'MOTD' && original(k.key) !== undefined) })).filter((g) => g.keys.length > 0),
  );
  const known = $derived(new Set(CONFIG_GROUPS.flatMap((g) => g.keys.map((k) => (k.key.includes('.') ? k.key.split('.')[0] : k.key)))));
  const otherKeys = $derived(Object.keys(draft).filter((k) => k !== 'version' && k !== 'MOTD' && !known.has(k)));

  const dirtyKeys = $derived([
    ...groups.flatMap((g) => g.keys.map((k) => k.key)),
    ...(changed('MOTD') ? ['MOTD'] : []),
    ...otherKeys,
  ].filter((k) => changed(k)));

  let invalid = $state<string[]>([]);
  function updateJson(key: string, input: string) {
    invalid = invalid.filter(k => k !== key);
    try { set(key, JSON.parse(input)); }
    catch { invalid.push(key); }
  }

  async function save() {
    if (invalid.length) return;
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
  const DEFAULT_OPEN = ['general_and_enforcement'];
  const hasMotd = $derived(original('MOTD') !== undefined);
  const isOpen = (id: string) => openGroups[id] ?? DEFAULT_OPEN.includes(id);

  function linesOf(value: unknown): string {
    return Array.isArray(value) ? value.map(String).join('\n') : '';
  }
  function fromLines(text: string): string[] {
    return text.split('\n').map((l) => l.trim()).filter(Boolean);
  }
</script>


{#if loading}
  <div class="card h-24 animate-pulse"></div>
{:else if !exists}
  <EmptyState icon={Settings2} title="PalDefender has not written its settings yet">
    <p>The mod creates <code>PalDefender/Config.json</code> the first time the server starts with it loaded. Start the server once; its settings can then be edited here.</p>
  </EmptyState>
{:else}
  <div class="flex flex-wrap items-center justify-between gap-3">
    <p class="hint">
      <code>PalDefender/Config.json</code> · {groups.reduce((n, g) => n + g.keys.length, 0) + otherKeys.length} settings
      · {#if dirtyKeys.length}<span class="text-warning-300">{dirtyKeys.length} unsaved</span>{:else}no changes{/if}
    </p>
    <div class="flex items-center gap-2">
      {#if canManage}
        <button type="button" onclick={reload} disabled={busy || !$isServerRunning} class="btn btn-ghost btn-sm gap-2"
                title="Ask the running mod to re-read its files (needs its REST API enabled)"><RotateCw size={12} /> Reload config</button>
        <button type="button" onclick={save} disabled={busy || dirtyKeys.length === 0 || invalid.length > 0} class="btn btn-primary btn-sm gap-2"><Save size={13} /> Save</button>
      {:else}
        <span class="hint">Read-only: you need <code>MODS_MANAGE</code> to change these.</span>
      {/if}
    </div>
  </div>

  <Callout tone="info">
    The message of the day is edited on its own page:
    <a href="/paldefender/motd" class="font-semibold underline">PalDefender › MOTD</a>.
  </Callout>

  <div class="space-y-3">
    {#each groups as group (group.id)}
      <div class="card p-0!">
        <button type="button" onclick={() => toggle(group.id)} class="hover:bg-surface-800/40 flex w-full items-center justify-between gap-3 rounded-t px-5 py-3.5 text-left" aria-expanded={isOpen(group.id)}>
          <span>
            <span class="card-header mb-0!">{group.label}</span>
            <span class="hint block">{group.keys.length} settings{group.keys.some((k) => changed(k.key)) ? ' · unsaved changes' : ''}</span>
          </span>
          <span class="text-muted text-lg leading-none">{isOpen(group.id) ? '−' : '+'}</span>
        </button>
        {#if isOpen(group.id)}
          <div class="border-surface-700/50 divide-surface-700/50 divide-y border-t">
            {#each group.keys as k (k.key)}
              {@const value = get(k.key)}
              <div class="flex flex-wrap items-start gap-4 px-5 py-3 text-sm {k.legacy ? 'opacity-60' : ''}">
                <div class="min-w-0 flex-1 basis-64">
                  <p class="text-surface-50 font-mono break-all">{k.key.replace(`${WEBHOOKS}.`, '')}</p>
                  <p class="hint">{k.description}</p>
                  {#if k.legacy}<p class="text-warning-300 text-xs">Inactive in current builds; generated for compatibility.</p>{/if}
                  {#if changed(k.key)}<p class="text-warning-300 text-xs font-semibold tracking-wider uppercase">Unsaved</p>{/if}
                  <p class="hint mt-0.5 font-mono">{k.type} · default {k.fallback || '—'}</p>
                </div>
                <div class="w-full shrink-0 sm:w-64">
                  {#if k.type === 'bool'}
                    <Switch checked={value === true} disabled={!canManage} name={k.key} onchange={(v) => set(k.key, v)} class="mt-1" />
                  {:else if k.type === 'int' || k.type === 'float'}
                    <input type="number" step={k.type === 'float' ? 'any' : '1'} value={typeof value === 'number' ? value : ''} disabled={!canManage}
                           onchange={(e) => set(k.key, Number(e.currentTarget.value))} class="input w-full font-mono" />
                  {:else if k.type === 'string[]'}
                    <textarea rows="2" value={linesOf(value)} disabled={!canManage} onchange={(e) => set(k.key, fromLines(e.currentTarget.value))}
                              class="input w-full font-mono" spellcheck="false" placeholder="one entry per line"></textarea>
                  {:else}
                    <input type="text" value={typeof value === 'string' ? value : ''} disabled={!canManage} onchange={(e) => set(k.key, e.currentTarget.value)}
                           class="input w-full font-mono" spellcheck="false" />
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
        <p class="hint mb-4">Not in the wiki's reference. Keep each value's type; PalDefender writes this file back itself.</p>
        <div class="space-y-2">
          {#each otherKeys as key (key)}
            {@const value = draft[key]}
            <div class="flex flex-wrap items-center gap-3 text-sm">
              <code class="text-surface-50 w-60 font-mono break-all">{key}</code>
              <input type="text" value={JSON.stringify(value)} disabled={!canManage} spellcheck="false"
                     aria-label={key} aria-invalid={invalid.includes(key)}
                     onchange={(e) => updateJson(key, e.currentTarget.value)}
                     class="input min-w-60 flex-1 font-mono" />
              {#if invalid.includes(key)}<span class="text-error-300" role="alert">Enter valid JSON for {key}.</span>{/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <p class="hint px-1">
      Changes take effect after <code>/reloadcfg</code> or a restart. PalDefender writes this file back itself; its wiki advises
      stopping the server before editing, or reloading right after saving.
    </p>
  </div>
{/if}
