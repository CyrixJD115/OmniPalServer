<script lang="ts">
  /**
   * Update one instance's game build, choosing the Steam login, then
   * following the job live: the QR code or Steam Guard prompt it waits on,
   * its output, and how it ended. Opened from the Game Updates page, the
   * instance cards and the lifecycle bar.
   *
   * Logins: automatic (saved account, else the panel's Steam sign-in, else
   * anonymous) · the Steam sign-in · the saved account · a QR code or a
   * password for this update only (optionally remembered as a Steam token,
   * never the password) · anonymous.
   */
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { playersHint } from '$stores/index';
  import { Download, QrCode as QrIcon, User, UserX, Wand2, KeyRound, X, CircleStop } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import SteamPromptView from './SteamPromptView.svelte';
  import type { UpdateJobStatus, UpdateLogin } from '$types/index';

  let { instanceId, instanceName, onclose }: {
    instanceId: string;
    instanceName: string;
    onclose: () => void;
  } = $props();

  let info = $state<UpdateJobStatus | null>(null);
  let login = $state<UpdateLogin>('auto');
  let remember = $state(false);
  let username = $state('');
  let password = $state('');
  let starting = $state(false);
  /** The job we follow: set once an update has been asked for (or one runs). */
  let following = $state(false);
  /** `live.started_at` of the job before ours, to tell ours apart. */
  let previousStart = $state<string | null>(null);
  let pane = $state<HTMLElement | null>(null);

  const live = $derived(info?.live ?? null);
  const ours = $derived(!!live && live.kind === 'update' && live.started_at !== previousStart);
  const running = $derived(ours && !!live?.running);
  const finished = $derived(ours && !!live && !live.running && live.ok !== null);
  const session = $derived(info?.steam_session ?? null);
  /** The sign-in's account is shown to panel administrators only. */
  const sessionName = $derived(session ? (session.account ? `the panel's Steam sign-in (${session.account})` : "the panel's Steam sign-in") : '');
  const canRemember = $derived(!!info?.can_remember);
  const autoPicks = $derived(
    info?.steam_login ? 'the saved Steam account' : session ? sessionName : 'an anonymous session',
  );

  async function refresh() {
    try {
      info = await api.updateStatus(instanceId);
    } catch (e: any) {
      if (!info) addToast(`Could not load the update status: ${e.message}`, 'error');
    }
  }

  // First load: follow a job that is already running.
  void refresh().then(() => {
    if (info?.live.running && info.live.kind === 'update') {
      following = true;
      previousStart = null;
    } else {
      previousStart = info?.live.started_at ?? null;
    }
  });

  const timer = setInterval(() => {
    if (following && !document.hidden && !finished) void refresh();
  }, 1500);
  onDestroy(() => clearInterval(timer));

  $effect(() => {
    live?.lines.length;
    if (pane) pane.scrollTop = pane.scrollHeight;
  });

  async function start() {
    starting = true;
    try {
      previousStart = info?.live.started_at ?? null;
      const options =
        login === 'password'
          ? { login, username: username.trim(), password, remember: remember && canRemember }
          : login === 'qr'
            ? { login, remember: remember && canRemember }
            : { login };
      const res = await api.serverUpdate(options, instanceId);
      password = '';
      following = true;
      const hint = playersHint(res.players_online);
      addToast(hint ? `${res.message} — ${hint}.` : res.message, res.success ? 'success' : 'error', 6000);
      void refresh();
    } catch (e: any) {
      addToast(`Update failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    starting = false;
  }

  async function sendCode(code: string) {
    try {
      await api.updateInput(code, instanceId);
      void refresh();
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
  }

  async function abort() {
    try {
      const res = await api.updateAbort(instanceId);
      addToast(res.message, 'info');
      void refresh();
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
  }

  const passwordOk = $derived(/^[A-Za-z0-9_]{1,64}$/.test(username.trim()) && password.length > 0);
  const canStart = $derived(
    !!info && ['running', 'stopped', 'crashed'].includes(info.status) && !starting &&
      (login !== 'password' || passwordOk),
  );

  type Choice = { id: UpdateLogin; label: string; hint: string; icon: typeof Wand2; show: boolean };
  const choices = $derived<Choice[]>([
    { id: 'auto', label: 'Automatic', hint: `Uses ${autoPicks}.`, icon: Wand2, show: true },
    { id: 'session', label: `Steam sign-in${session?.account ? ` (${session.account})` : ''}`, hint: "The panel's remembered Steam sign-in, set up by an administrator. Nothing to type.", icon: User, show: !!session },
    { id: 'account', label: 'Saved Steam account', hint: 'The account and password saved under Instances › Edit (SteamCMD).', icon: KeyRound, show: !!info?.steam_login },
    { id: 'qr', label: 'Scan a QR code', hint: 'Sign in with the Steam app on your phone. No password touches the panel.', icon: QrIcon, show: true },
    { id: 'password', label: 'Account and password, this once', hint: 'Used for this download and not saved. Steam Guard codes are asked for here.', icon: KeyRound, show: true },
    { id: 'anonymous', label: 'Anonymous', hint: 'No login. Steam often refuses brand-new builds to anonymous sessions for a few hours.', icon: UserX, show: true },
  ]);
</script>

<div class="modal-overlay" role="dialog" aria-modal="true" tabindex="-1"
     onclick={(e) => { if (e.target === e.currentTarget && !running) onclose(); }}
     onkeydown={(e) => { if (e.key === 'Escape' && !running) onclose(); }}>
  <div class="card modal-panel max-w-2xl space-y-4">
    <div class="flex items-start justify-between gap-3">
      <div>
        <h2 class="text-surface-50 text-sm font-bold tracking-wider uppercase">Update {instanceName}</h2>
        <p class="hint">Saves and stops the server, downloads the latest Palworld build, then starts it. If the download fails, the installed build starts so the world stays up.</p>
      </div>
      <button type="button" class="btn btn-neutral btn-sm" onclick={onclose} aria-label="Close"><X size={14} /></button>
    </div>

    {#if !info}
      <div class="bg-surface-900/40 h-40 animate-pulse rounded"></div>
    {:else if !following}
      <fieldset class="space-y-2">
        <legend class="text-muted mb-1 text-[10px] tracking-wider uppercase">Steam login</legend>
        {#each choices.filter((c) => c.show) as c (c.id)}
          {@const Icon = c.icon}
          <label class="border-surface-700/50 hover:border-surface-500 flex cursor-pointer items-start gap-3 rounded border px-3 py-2 {login === c.id ? 'border-primary-500/60 bg-primary-500/5' : ''}">
            <input type="radio" name="update-login" value={c.id} bind:group={login} class="mt-1" />
            <span class="min-w-0">
              <span class="text-surface-50 flex items-center gap-2 text-sm font-semibold"><Icon size={13} /> {c.label}</span>
              <span class="hint block">{c.hint}</span>
            </span>
          </label>
        {/each}
      </fieldset>

      {#if login === 'password'}
        <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label class="flex flex-col gap-1">
            <span class="text-muted text-[10px] tracking-wider uppercase">Steam account name</span>
            <input bind:value={username} class="input font-mono" autocomplete="username" maxlength="64" />
          </label>
          <label class="flex flex-col gap-1">
            <span class="text-muted text-[10px] tracking-wider uppercase">Password</span>
            <input bind:value={password} type="password" class="input" autocomplete="current-password" maxlength="256" />
          </label>
        </div>
      {/if}
      {#if (login === 'qr' || login === 'password') && canRemember}
        <label class="text-surface-300 flex items-start gap-2 text-xs">
          <input type="checkbox" bind:checked={remember} class="mt-0.5" />
          <span>Make this the panel's Steam sign-in, used by every instance's updates. The panel keeps only Steam's sign-in token (never the password); sign out under Settings › Game Updates. Leave unticked for a throwaway login that leaves nothing behind.</span>
        </label>
      {:else if login === 'qr' || login === 'password'}
        <p class="hint">One-time login: used for this download only, nothing is kept.</p>
      {/if}
      {#if info.status !== 'running' && info.status !== 'stopped' && info.status !== 'crashed'}
        <Callout tone="info">The server is {info.status}. An update can start once it is running, stopped or crashed.</Callout>
      {/if}

      <div class="flex justify-end gap-2">
        <button type="button" class="btn btn-neutral" onclick={onclose}>Cancel</button>
        <button type="button" class="btn btn-primary gap-2" disabled={!canStart} onclick={start}>
          <Download size={13} /> {starting ? 'Starting…' : 'Update now'}
        </button>
      </div>
    {:else}
      <div class="flex flex-wrap items-center gap-2 text-xs">
        {#if running}
          <span class="chip chip-neutral">updating · {live?.login}</span>
        {:else if finished}
          <span class="chip {live?.ok ? 'chip-success' : 'chip-danger'}">{live?.ok ? 'done' : 'failed'}</span>
        {:else}
          <span class="chip chip-neutral">{info.status === 'stopping' ? 'stopping the server…' : 'waiting for the server to stop…'}</span>
        {/if}
      </div>

      {#if running && live?.prompt}
        <SteamPromptView prompt={live.prompt} oncode={sendCode} />
      {/if}

      {#if finished && live?.outcome}
        <Callout tone={live.ok ? 'success' : 'danger'}>
          <p class="font-semibold">{live.outcome}</p>
          {#if !live.ok && info.last_update?.hint}<p class="mt-1 text-xs">{info.last_update.hint}</p>{/if}
        </Callout>
      {/if}

      {#if ours && live?.lines.length}
        <pre bind:this={pane} class="bg-surface-900/60 max-h-64 overflow-auto rounded p-2 font-mono text-[11px] whitespace-pre-wrap">{live.lines.join('\n')}</pre>
      {/if}

      <div class="flex justify-end gap-2">
        {#if running}
          <button type="button" class="btn btn-danger gap-2" onclick={abort}
                  title="Stop the download; the installed build starts">
            <CircleStop size={13} /> Abort update
          </button>
        {/if}
        <button type="button" class="btn btn-neutral" onclick={onclose}>{running ? 'Hide' : 'Close'}</button>
      </div>
      {#if running}
        <p class="hint text-right">Hiding this keeps the update running; open it again to answer Steam's prompts.</p>
      {/if}
    {/if}
  </div>
</div>
