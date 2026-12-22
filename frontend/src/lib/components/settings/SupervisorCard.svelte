<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirty);
  /**
   * Per-instance supervisor: whether a crashed server comes back by itself,
   * how many crashes are tolerated, and how long each rung of the graceful
   * stop ladder gets. Only these six keys are sent back; the restart
   * schedule has its own page and its live state its own stream.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId } from '$stores/instances';
  import { Save } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';
  import Switch from '$components/ui/Switch.svelte';
  import Callout from '$components/ui/Callout.svelte';

  let { canEdit }: { canEdit: boolean } = $props();

  const KEYS = ['auto_restart_delay', 'max_crashes', 'stop_timeout', 'kill_timeout', 'ready_settle_seconds'] as const;
  type Key = (typeof KEYS)[number];
  type Draft = { auto_restart: boolean } & Record<Key, number>;

  const DEFAULTS: Draft = { auto_restart: true, auto_restart_delay: 10, max_crashes: 5, stop_timeout: 30, kill_timeout: 10, ready_settle_seconds: 30 };

  let draft = $state<Draft>(structuredClone(DEFAULTS));
  let saved = $state<Draft>(structuredClone(DEFAULTS));
  let facts = $state<{ crash_count: number; ready: boolean } | null>(null);
  let loading = $state(true);
  let saving = $state(false);

  const dirty = $derived(JSON.stringify(draft) !== JSON.stringify(saved));
  const num = (k: Key) => Number(draft[k] ?? 0);
  function setNum(k: Key, raw: string) {
    draft = { ...draft, [k]: Number(raw) };
  }

  async function load() {
    const mine = ++epoch;
    try {
      const s = (await api.getServerSettings()) as Record<string, unknown>;
      if (mine !== epoch) return;
      const next = { ...DEFAULTS } as Draft;
      if (typeof s.auto_restart === 'boolean') next.auto_restart = s.auto_restart;
      for (const k of KEYS) if (typeof s[k] === 'number') next[k] = s[k] as number;
      draft = next;
      saved = structuredClone(next);
      facts = { crash_count: Number(s.crash_count ?? 0), ready: s.ready === true };
    } catch (e: any) {
      addToast(`Could not load the supervisor settings: ${e.message}`, 'error');
    }
    if (mine === epoch) loading = false;
  }
  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    loading = true;
    void load();
  });

  async function save() {
    saving = true;
    try {
      await api.updateServerSettings({ ...draft });
      addToast('Supervisor settings saved', 'success');
      await load();
    } catch (e: any) {
      addToast(`Save failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    saving = false;
  }
</script>

<div class="card space-y-5">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="card-header mb-1! flex items-center gap-2">Supervisor</h2>
      <p class="hint">Crash recovery and the graceful-stop ladder of the active instance.</p>
    </div>
    {#if facts}
      <div class="flex items-center gap-2">
        <span class="chip {facts.ready ? 'chip-success' : 'chip-neutral'}">{facts.ready ? 'world ready' : 'not running'}</span>
        <span class="chip chip-neutral" title="Restarts caused by crashes since the panel started">crashes: {facts.crash_count}</span>
      </div>
    {/if}
  </div>

  {#if loading}
    <div class="bg-surface-900/40 h-40 animate-pulse rounded"></div>
  {:else}
    <div class="border-surface-700/50 flex items-center justify-between gap-4 rounded border px-4 py-3">
      <div class="min-w-0">
        <p class="text-surface-50 text-sm font-semibold">Restart on crash</p>
        <p class="hint">Bring the server back when it exits on its own. A manual stop stays stopped.</p>
      </div>
      <Switch bind:checked={draft.auto_restart} disabled={!canEdit} name="Restart on crash" />
    </div>

    <div class="grid grid-cols-1 gap-x-6 gap-y-5 sm:grid-cols-2 xl:grid-cols-3">
      <Field label="Restart delay" hint="Seconds to wait before a crashed server is started again.">
        <div class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
          <input type="number" min="1" max="3600" value={num('auto_restart_delay')} disabled={!canEdit}
                 oninput={(e) => setNum('auto_restart_delay', e.currentTarget.value)} class="input font-mono" />
          <span class="text-muted text-xs">s</span>
        </div>
      </Field>
      <Field label="Max crashes" hint="Crashes before the supervisor gives up and leaves it stopped.">
        <input type="number" min="1" max="100" value={num('max_crashes')} disabled={!canEdit}
               oninput={(e) => setNum('max_crashes', e.currentTarget.value)} class="input font-mono" />
      </Field>
      <Field label="World-ready settle" hint="Palworld's REST API answers before its world has loaded. The server counts as running only once the API has kept answering this long.">
        <div class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
          <input type="number" min="0" max="600" value={num('ready_settle_seconds')} disabled={!canEdit}
                 oninput={(e) => setNum('ready_settle_seconds', e.currentTarget.value)} class="input font-mono" />
          <span class="text-muted text-xs">s</span>
        </div>
      </Field>
      <Field label="Graceful stop timeout" hint="How long a save-and-shutdown may take before the server is killed.">
        <div class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
          <input type="number" min="1" max="600" value={num('stop_timeout')} disabled={!canEdit}
                 oninput={(e) => setNum('stop_timeout', e.currentTarget.value)} class="input font-mono" />
          <span class="text-muted text-xs">s</span>
        </div>
      </Field>
      <Field label="Kill timeout" hint="How long the killed process gets to exit before it is abandoned.">
        <div class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
          <input type="number" min="1" max="600" value={num('kill_timeout')} disabled={!canEdit}
                 oninput={(e) => setNum('kill_timeout', e.currentTarget.value)} class="input font-mono" />
          <span class="text-muted text-xs">s</span>
        </div>
      </Field>
    </div>

    {#if canEdit}
      <div class="flex flex-wrap items-center gap-3">
        <button type="button" onclick={save} disabled={saving || !dirty} class="btn btn-primary gap-2">
          <Save size={13} /> Save
        </button>
        {#if dirty}<span class="text-warning-300 text-xs font-semibold tracking-wider uppercase">Unsaved changes</span>{/if}
      </div>
    {:else}
      <Callout tone="info">You need <code>SERVER_MANAGE</code> on this instance to change these.</Callout>
    {/if}
  {/if}
</div>
