<script lang="ts">
  /**
   * "Sign in with Steam" for the whole panel: a QR code scanned with the
   * Steam app, or an account and password with Steam Guard. The servers keep
   * running meanwhile. Only Steam's sign-in token is kept (never the
   * password), and every instance's updates can use it, including the
   * unattended ones.
   */
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { ago } from '$lib/utils';
  import { LogIn, LogOut, QrCode as QrIcon, KeyRound, CircleStop, ShieldCheck } from '@lucide/svelte';
  import Callout from '$components/ui/Callout.svelte';
  import SteamPromptView from './SteamPromptView.svelte';
  import type { SteamSessionStatus } from '$types/index';

  let { canEdit }: { canEdit: boolean } = $props();

  let info = $state<SteamSessionStatus | null>(null);
  let error = $state('');
  let method = $state<'qr' | 'password' | null>(null);
  let username = $state('');
  let password = $state('');
  let busy = $state(false);
  let pane = $state<HTMLElement | null>(null);

  const live = $derived(info?.live ?? null);
  const running = $derived(!!live?.running);
  const session = $derived(info?.session ?? null);

  async function refresh() {
    try {
      info = await api.steamSession();
      error = '';
    } catch (e: any) {
      error = e.message.replace(/^API Error \d+: /, '');
    }
  }
  void refresh();
  const timer = setInterval(() => {
    if (running && !document.hidden) void refresh();
  }, 1500);
  onDestroy(() => clearInterval(timer));

  $effect(() => {
    live?.lines.length;
    if (pane) pane.scrollTop = pane.scrollHeight;
  });

  async function begin() {
    if (!method) return;
    busy = true;
    try {
      await api.steamSignIn(method === 'qr' ? { method } : { method, username: username.trim(), password });
      password = '';
      await refresh();
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
    busy = false;
  }

  async function sendCode(code: string) {
    try {
      await api.steamSignInInput(code);
      void refresh();
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
  }

  async function cancel() {
    await api.steamSignInCancel().catch(() => {});
    void refresh();
  }

  async function signOut() {
    busy = true;
    try {
      const res = await api.steamSignOut();
      addToast(res.message, 'success');
      method = null;
      await refresh();
    } catch (e: any) {
      addToast(e.message.replace(/^API Error \d+: /, ''), 'error');
    }
    busy = false;
  }

  const passwordOk = $derived(/^[A-Za-z0-9_]{1,64}$/.test(username.trim()) && password.length > 0);
</script>

<div class="card space-y-4">
  <div>
    <h2 class="card-header mb-1! flex items-center gap-2"><ShieldCheck size={15} /> Steam sign-in</h2>
    <p class="hint">Steam often refuses anonymous downloads of a brand-new build for hours after a patch. Sign in once and every instance's updates use this account, automatic ones too. Servers keep running while you sign in. The panel keeps only Steam's sign-in token, never your password; a free account works.</p>
  </div>

  {#if error}
    <Callout tone="danger">{error}</Callout>
  {:else if !info}
    <div class="bg-surface-900/40 h-24 animate-pulse rounded"></div>
  {:else}
    {#if session && !running}
      <div class="border-surface-700/50 flex flex-wrap items-center justify-between gap-3 rounded border px-4 py-3">
        <div>
          <p class="text-surface-50 text-sm font-semibold">Signed in as <span class="font-mono">{session.account}</span></p>
          <p class="text-muted text-xs">since {ago(session.saved_at)} · via {session.via === 'qr' ? 'QR code' : 'password'}</p>
        </div>
        {#if canEdit}
          <button type="button" class="btn btn-neutral btn-sm gap-2" disabled={busy} onclick={signOut}><LogOut size={12} /> Sign out</button>
        {/if}
      </div>
    {/if}

    {#if running && live}
      <div class="flex items-center gap-2 text-xs">
        <span class="chip chip-neutral">signing in · {live.login === 'qr' ? 'QR code' : 'password'}</span>
      </div>
      {#if live.prompt}
        <SteamPromptView prompt={live.prompt} oncode={sendCode} />
      {:else}
        <p class="hint">Talking to Steam…</p>
      {/if}
      {#if live.lines.length}
        <pre bind:this={pane} class="bg-surface-900/60 max-h-40 overflow-auto rounded p-2 font-mono text-[11px] whitespace-pre-wrap">{live.lines.join('\n')}</pre>
      {/if}
      {#if canEdit}
        <div class="flex justify-end">
          <button type="button" class="btn btn-danger btn-sm gap-2" onclick={cancel}><CircleStop size={12} /> Cancel sign-in</button>
        </div>
      {/if}
    {:else}
      {#if live?.kind === 'signin' && live.ok === false && live.outcome}
        <Callout tone="danger">{live.outcome}</Callout>
      {/if}
      {#if canEdit}
        <div class="flex flex-wrap gap-2">
          <button type="button" class="btn {method === 'qr' ? 'btn-primary' : 'btn-neutral'} gap-2" onclick={() => (method = 'qr')}>
            <QrIcon size={13} /> {session ? 'Switch account' : 'Sign in'} with a QR code
          </button>
          <button type="button" class="btn {method === 'password' ? 'btn-primary' : 'btn-neutral'} gap-2" onclick={() => (method = 'password')}>
            <KeyRound size={13} /> …with account and password
          </button>
        </div>
        {#if method === 'qr'}
          <div class="flex flex-wrap items-center justify-between gap-3">
            <p class="hint min-w-0 flex-1">A QR code appears here; scan it in the Steam app (Steam Guard › Scan a QR code). Nothing is typed into the panel.</p>
            <button type="button" class="btn btn-primary gap-2" disabled={busy} onclick={begin}><LogIn size={13} /> Show QR code</button>
          </div>
        {:else if method === 'password'}
          <div class="grid grid-cols-1 items-end gap-3 sm:grid-cols-[1fr_1fr_auto]">
            <label class="flex flex-col gap-1">
              <span class="text-muted text-[10px] tracking-wider uppercase">Steam account name</span>
              <input bind:value={username} class="input font-mono" autocomplete="username" maxlength="64" />
            </label>
            <label class="flex flex-col gap-1">
              <span class="text-muted text-[10px] tracking-wider uppercase">Password</span>
              <input bind:value={password} type="password" class="input" autocomplete="current-password" maxlength="256" />
            </label>
            <button type="button" class="btn btn-primary gap-2" disabled={busy || !passwordOk} onclick={begin}><LogIn size={13} /> Sign in</button>
          </div>
          <p class="hint">The password goes to Steam for this sign-in only and is not stored. Steam Guard codes are asked for here.</p>
        {/if}
      {:else if !session}
        <Callout tone="info">Nobody is signed in to Steam on this panel. Signing in needs the global <code>SETTINGS_EDIT</code> permission.</Callout>
      {/if}
    {/if}
  {/if}
</div>
