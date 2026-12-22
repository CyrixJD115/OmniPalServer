<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirty);
  /**
   * Game-build updates for the active instance: installed vs latest build,
   * how the last update went (with Steam's own reason when it failed),
   * Update now (the dialog picks the Steam login and shows QR / Steam Guard
   * prompts), and the update policy — update before each start, and
   * automatic updates once the server is empty. A restart never updates by
   * itself; this does.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId, activeInstance } from '$stores/instances';
  import { serverStatus } from '$stores/index';
  import { userPermissions } from '$stores/auth';
  import { ago } from '$lib/utils';
  import { Download, RefreshCw, Save } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';
  import Switch from '$components/ui/Switch.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import UpdateDialog from '$lib/components/updates/UpdateDialog.svelte';
  import type { ServerVersion, UpdatePolicy } from '$types/index';

  let { canEdit }: { canEdit: boolean } = $props();

  const DEFAULTS: UpdatePolicy = { on_start: true, auto: false, check_minutes: 30 };

  let info = $state<ServerVersion | null>(null);
  let draft = $state<UpdatePolicy>({ ...DEFAULTS });
  let saved = $state<UpdatePolicy>({ ...DEFAULTS });
  let loading = $state(true);
  let saving = $state(false);
  let dialogOpen = $state(false);
  let showDetails = $state(false);

  const dirty = $derived(JSON.stringify(draft) !== JSON.stringify(saved));
  const status = $derived($serverStatus.status);
  const canUpdate = $derived(['running', 'stopped', 'crashed'].includes(status));
  // The live report (status stream) is fresher than the last fetch.
  const report = $derived($serverStatus.update ?? info?.last_update ?? null);

  async function load(reset = false) {
    const mine = ++epoch;
    try {
      const v = await api.serverVersion();
      if (mine !== epoch) return;
      info = v;
      const policy = { ...DEFAULTS, ...(v.policy ?? {}) };
      if (reset || !dirty) draft = { ...policy };
      saved = { ...policy };
    } catch (e: any) {
      addToast(`Could not load the game version: ${e.message}`, 'error');
    }
    if (mine === epoch) loading = false;
  }
  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    loading = true;
    void load();
  });
  // Refresh the build facts when an update finishes.
  let wasUpdating = false;
  $effect(() => {
    const now = status === 'updating';
    if (wasUpdating && !now) void load();
    wasUpdating = now;
  });


  async function save() {
    saving = true;
    try {
      await api.updateServerSettings({ updates: { ...draft, check_minutes: Number(draft.check_minutes) } });
      addToast('Update settings saved', 'success');
      await load(true);
    } catch (e: any) {
      addToast(`Save failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    saving = false;
  }

  const TRIGGER: Record<string, string> = { manual: 'Update now', on_start: 'before a start', install: 'first install', auto: 'automatic' };
  const LOGIN: Record<string, string> = {
    anonymous: 'anonymous', steam_account: 'saved Steam account', steam_signin: 'Steam sign-in', qr: 'QR code', password: 'one-time password', none: 'no',
  };
  const loginNow = $derived(
    info?.steam_login ? 'saved Steam account' : info?.steam_session ? (info.steam_session.account ? `panel Steam sign-in (${info.steam_session.account})` : "the panel's Steam sign-in") : 'anonymous',
  );
</script>

<div class="card space-y-5">
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div>
      <h2 class="card-header mb-1! flex items-center gap-2">Game updates</h2>
      <p class="hint">Restart reuses the installed files. Updating downloads the latest Palworld build while the server is stopped.</p>
    </div>
    <button type="button" onclick={() => void load()} class="btn btn-neutral btn-sm gap-2" disabled={loading}>
      <RefreshCw size={12} /> Check
    </button>
  </div>

  {#if loading && !info}
    <div class="bg-surface-900/40 h-40 animate-pulse rounded"></div>
  {:else if info}
    <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
      <div class="border-surface-700/50 rounded border px-4 py-3">
        <p class="text-muted text-[10px] tracking-wider uppercase">Installed build</p>
        <p class="text-surface-50 font-mono text-lg font-bold">{info.installed.build_id ?? 'not installed'}</p>
        {#if info.game_version}<p class="text-muted font-mono text-xs">server reports {info.game_version}</p>{/if}
      </div>
      <div class="border-surface-700/50 rounded border px-4 py-3">
        <p class="text-muted text-[10px] tracking-wider uppercase">Latest public build</p>
        {#if info.latest.ok}
          <p class="text-surface-50 font-mono text-lg font-bold">{info.latest.build_id ?? info.latest.manifest_id ?? '?'}</p>
          <p class="text-muted text-xs">from steamcmd.net</p>
        {:else}
          <p class="text-surface-300 text-sm">unknown</p>
          <p class="text-muted truncate text-xs" title={info.latest.error}>{info.latest.error ?? 'Steam could not be reached'}</p>
        {/if}
      </div>
      <div class="border-surface-700/50 flex flex-col justify-center gap-1 rounded border px-4 py-3">
        {#if status === 'updating'}
          <span class="chip chip-neutral self-start">updating now…</span>
        {:else if info.update_available}
          <span class="chip chip-warning self-start">update available</span>
          <p class="text-muted text-xs">Players on the patched client cannot join until this server updates.</p>
        {:else if info.latest.ok && info.installed.build_id}
          <span class="chip chip-success self-start">up to date</span>
        {:else}
          <span class="chip chip-neutral self-start">unknown</span>
        {/if}
        <p class="text-muted text-xs">Unattended updates log in as: {loginNow}</p>
      </div>
    </div>

    {#if report}
      <Callout tone={report.ok ? 'success' : 'danger'}>
        <p class="font-semibold">
          {#if report.ok}
            {report.from_build === report.to_build ? `Build ${report.to_build ?? '?'} verified` : `Updated build ${report.from_build ?? 'none'} → ${report.to_build ?? '?'}`}
          {:else}
            Last update failed: {report.error ?? 'unknown error'}
          {/if}
        </p>
        <p class="text-xs opacity-80">{ago(report.at)} · {TRIGGER[report.trigger] ?? report.trigger} · {LOGIN[report.login] ?? report.login} login</p>
        {#if !report.ok && report.hint}<p class="mt-1 text-xs">{report.hint}</p>{/if}
        {#if !report.ok && report.details?.length}
          <button type="button" class="mt-1 text-xs underline" onclick={() => (showDetails = !showDetails)}>
            {showDetails ? 'Hide' : 'Show'} Steam output
          </button>
          {#if showDetails}
            <pre class="bg-surface-900/60 mt-1 max-h-48 overflow-auto rounded p-2 font-mono text-[11px] whitespace-pre-wrap">{report.details.join('\n')}</pre>
          {/if}
        {/if}
      </Callout>
    {/if}

    {#if canEdit}
      <div class="border-surface-700/50 flex flex-wrap items-end gap-3 rounded border px-4 py-3">
        <div class="min-w-0 flex-1">
          <p class="text-surface-50 text-sm font-semibold">Update now</p>
          <p class="hint">Saves and stops the server, downloads the latest build, and starts it again. If the download fails, the installed build is started so the world stays up.</p>
        </div>
        <button type="button" onclick={() => (dialogOpen = true)} disabled={!canUpdate && status !== 'updating'} class="btn btn-primary gap-2">
          <Download size={13} /> {status === 'updating' ? 'Follow update' : 'Update now'}
        </button>
      </div>
    {/if}

    <div class="border-surface-700/50 flex items-center justify-between gap-4 rounded border px-4 py-3">
      <div class="min-w-0">
        <p class="text-surface-50 text-sm font-semibold">Update before each start</p>
        <p class="hint">Every start and restart (manual or scheduled) first checks for a newer build and updates when one is out. Adds a few minutes only when there is something to download.</p>
      </div>
      <Switch bind:checked={draft.on_start} disabled={!canEdit} name="Update before each start" />
    </div>
    <div class="border-surface-700/50 space-y-3 rounded border px-4 py-3">
      <div class="flex items-center justify-between gap-4">
        <div class="min-w-0">
          <p class="text-surface-50 text-sm font-semibold">Automatic updates</p>
          <p class="hint">While the server runs, check for a new build and update as soon as nobody is online. After a patch, players on the new client can't join the old build, so the server usually empties by itself. Failed updates are retried with growing pauses.</p>
        </div>
        <Switch bind:checked={draft.auto} disabled={!canEdit} name="Automatic updates" />
      </div>
      {#if draft.auto}
        <Field label="Check every" hint="Minutes between checks (10–1440).">
          <div class="grid max-w-48 grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
            <input type="number" min="10" max="1440" bind:value={draft.check_minutes} disabled={!canEdit} class="input font-mono" />
            <span class="text-muted text-xs">min</span>
          </div>
        </Field>
      {/if}
    </div>

    {#if !info.steam_login && !info.steam_session}
      <p class="hint">Steam often refuses anonymous sessions a brand-new build for hours after a patch ("Access Denied"). Use <em>Update now</em> with a QR code or a one-time login{#if $userPermissions.includes('SETTINGS_EDIT')}, or <a href="/settings/updates" class="text-primary-400 hover:underline">sign the panel in with Steam</a> so automatic updates can log in too (only Steam's token is kept; a free account works){:else}, or ask a panel administrator to sign the panel in with Steam{/if}.</p>
    {/if}

    {#if canEdit}
      <div class="flex flex-wrap items-center gap-3">
        <button type="button" onclick={save} disabled={saving || !dirty} class="btn btn-primary gap-2">
          <Save size={13} /> Save
        </button>
        {#if dirty}<span class="text-warning-300 text-xs font-semibold tracking-wider uppercase">Unsaved changes</span>{/if}
      </div>
    {:else}
      <Callout tone="info">You need <code>SERVER_MANAGE</code> on this instance to update the game or change these.</Callout>
    {/if}
  {/if}
</div>

{#if dialogOpen && $activeInstance}
  <UpdateDialog instanceId={$activeInstance.id} instanceName={$activeInstance.name} onclose={() => { dialogOpen = false; void load(); }} />
{/if}
