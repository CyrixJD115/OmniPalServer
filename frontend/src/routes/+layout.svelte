<script lang="ts">
  import '../app.css';
  import Sidebar from '$components/layout/Sidebar.svelte';
  import ToastContainer from '$components/ui/ToastContainer.svelte';
  import { emptyStatus, serverStatus, consoleLines, errorStats, metrics } from '$stores/index';
  import { detectLevel } from '$lib/console';
  import { currentUser, authToken } from '$stores/auth';
  import { onMount, onDestroy } from 'svelte';
  import { api, setToken, API_BASE, discoverApiBase } from '$lib/api/client';
  import { wsManager } from '$lib/websocket';
  import { addToast } from '$stores/toast';
  import { page } from '$app/stores';
  import { confirmDiscardDrafts, hasDraft } from '$lib/drafts';
  import { afterNavigate, beforeNavigate, goto } from '$app/navigation';
  import { initShortcuts, registerShortcut } from '$lib/shortcuts';
  import { initTheme } from '$lib/theme';
  import { clearRegistry, activeInstanceId, activeInstance, activePermissions, loadInstances, loadHost, refreshInstances } from '$stores/instances';
  import { Menu } from '@lucide/svelte';
  import type { ConsoleLine } from '$types/index';

  let { children }: { children: import('svelte').Snippet } = $props();

  let sidebarOpen = $state(true);
  /** Phone/tablet navigation drawer (below the md breakpoint). */
  let mobileNavOpen = $state(false);
  // Navigating from the drawer closes it.
  $effect(() => {
    void $page.url.pathname;
    mobileNavOpen = false;
  });
  let checkingAuth = $state(true);
  let mounted = $state(false);
  let main = $state<HTMLElement>();
  beforeNavigate(({ from, to, willUnload, cancel }) => {
    if (to?.url?.pathname === '/login') return;
    if (willUnload) {
      if (hasDraft()) cancel(); // Use the browser's built-in unload prompt.
      return;
    }
    const leaving = from?.url?.pathname !== to?.url?.pathname;
    const settingsTab = from?.url?.pathname === '/backups' && from.url.searchParams.get('tab') !== to?.url?.searchParams.get('tab');
    if ((leaving || settingsTab) && !confirmDiscardDrafts()) cancel();
  });
  afterNavigate(({ from, to }) => {
    if (from?.url?.pathname !== to?.url?.pathname) main?.scrollTo(0, 0);
    showShortcuts = false;
  });

  // Navigation shortcuts live as long as the layout. Session polling and
  // instance subscriptions have separate lifetimes.
  const unsubs: Array<() => void> = [];
  const themeUnsub = initTheme();
  onDestroy(() => {
    for (const unsub of unsubs) unsub();
    themeUnsub?.();
    wsManager.disconnectAll();
  });

  function logout() {
    localStorage.removeItem('op_token');
    localStorage.removeItem('op_user');
    setToken('');
    clearRegistry();
    currentUser.set(null);
    authToken.set('');
    wsManager.disconnectAll();
    goto('/login');
  }

  let showShortcuts = $state(false);

  /** The Ctrl+<digit> page shortcuts; the help overlay lists the same rows. */
  const NAV_SHORTCUTS = [
    { key: '1', path: '/', label: 'Dashboard' },
    { key: '2', path: '/console', label: 'Console' },
    { key: '3', path: '/properties', label: 'World Settings' },
    { key: '4', path: '/backups', label: 'Backups' },
    { key: '5', path: '/players', label: 'Players' },
    { key: '6', path: '/performance', label: 'Performance' },
  ];

  onMount(async () => {
    const cleanup = initShortcuts();
    if (cleanup) unsubs.push(cleanup);

    unsubs.push(registerShortcut({ key: '?', description: 'Toggle this overlay', handler: () => showShortcuts = !showShortcuts }));
    unsubs.push(registerShortcut({ key: 'Escape', description: 'Close help', handler: () => showShortcuts = false }));
    for (const s of NAV_SHORTCUTS) {
      unsubs.push(registerShortcut({ key: s.key, ctrl: true, description: s.label, handler: () => goto(s.path) }));
    }

    const finish = () => { checkingAuth = false; mounted = true; };

    // Public endpoint: tells us whether a login is even required.
    let panel: { login_enabled: boolean } | null = null;
    try { panel = await api.getPanelSettings(); }
    catch {
      try {
        await discoverApiBase();
        panel = await api.getPanelSettings();
      } catch { /* backend still starting */ }
    }
    loginDisabled = panel?.login_enabled === false;

    // Restore the saved credentials BEFORE any authenticated fetch: the
    // instance listing used to run unauthenticated here, 401, and its failure
    // handler reset the persisted instance scope to 'default' — clobbering
    // the user's selection on every page reload.
    const savedToken = typeof localStorage !== 'undefined' ? localStorage.getItem('op_token') || '' : '';
    if (savedToken && !loginDisabled) {
      setToken(savedToken);
      authToken.set(savedToken);
    }

    if (savedToken || loginDisabled) {
      for (let attempt = 0; attempt < 40; attempt++) {
        try {
          const user = await api.getMe();
          currentUser.set(user as any);
          localStorage.setItem('op_user', JSON.stringify(user));
          // Resolve the scope before mounting pages that issue requests.
          await loadInstances().catch(() => {});
          finish();
          if (isLoginPage) goto('/', { replaceState: true });
          return;
        } catch (e) {
          if (String(e).includes('API Error 401')) { logout(); break; }
          if (attempt < 39) await new Promise(r => setTimeout(r, 250));
        }
      }
    }
    finish();
    if (!$currentUser && !isLoginPage) goto('/login');
  });

  let loginDisabled = $state(false);
  const isLoginPage = $derived($page.url.pathname === '/login');
  const signedIn = $derived(mounted && !!$currentUser && !isLoginPage);
  const canConsole = $derived($activePermissions.includes('CONSOLE_VIEW'));
  const canStatus = $derived($activePermissions.includes('SERVER_VIEW'));
  const instance = $derived($activeInstance?.id ?? '');
  const panelPage = $derived(/^\/(instances|users|roles|audit|settings(?!\/server))(?:\/|$)/.test($page.url.pathname));

  $effect(() => {
    if (!signedIn) return;
    void loadHost();
    const refresh = () => void refreshInstances();
    const timer = setInterval(refresh, 8000);
    document.addEventListener('visibilitychange', refresh);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  });

  $effect(() => {
    const id = instance;
    consoleLines.clear();
    errorStats.set([]);
    metrics.set(null);
    serverStatus.set(emptyStatus());
    if (!signedIn || !id || id !== $activeInstanceId) return;

    const query = `instance=${encodeURIComponent(id)}`;
    const streams: Array<() => void> = [];
    let disposed = false;
    let reading = false;
    async function refreshStatus() {
      if (reading || disposed) return;
      reading = true;
      try {
        const status = await api.getServerStatus();
        if (!disposed) serverStatus.set(status);
      } catch { /* A later refresh can recover. */ }
      finally { reading = false; }
    }
    if (canConsole) streams.push(wsManager.connect(`${API_BASE}/console/ws?${query}`, onConsoleMessage));
    if (canStatus) {
      streams.push(wsManager.connect(`${API_BASE}/performance/ws?${query}`, onMetricsMessage));
      void refreshStatus();
      // The console stream only reports transitions, not uptime or player
      // counts. Some accounts can read status but have no console access.
      const timer = setInterval(() => { if (!document.hidden) void refreshStatus(); }, 15000);
      streams.push(() => clearInterval(timer));
    }
    return () => {
      disposed = true;
      for (const unsubscribe of streams) unsubscribe();
    };
  });

  // An instance-specific role can allow sending messages or managing
  // players without the detailed /server/status permission.
  $effect(() => {
    if (signedIn && !canStatus && $activeInstance) {
      const status = $activeInstance.status as typeof $serverStatus.status;
      serverStatus.update(s => s.status === status ? s : { ...s, status });
    }
  });

  function onConsoleMessage(data: Record<string, unknown>) {
    if (data.type === 'hello' && data.resumed === false) {
      consoleLines.clear();
    } else if (data.type === 'status') {
      // A new object per frame would emit on every message and invalidate
      // everything reading this store; only real transitions update it.
      const next = data.status as typeof $serverStatus.status;
      const action = (data.action ?? null) as typeof $serverStatus.action;
      const restart = (data.restart ?? null) as typeof $serverStatus.restart;
      const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
      // Only real transitions update the store.
      if (next !== $serverStatus.status || !same(action, $serverStatus.action) || !same(restart, $serverStatus.restart)) {
        serverStatus.update(status => ({ ...status, status: next, action, restart }));
      }
    } else if (data.type === 'error_stats') {
      errorStats.set(data.errors as never);
    } else if (data.type === 'gap') {
      addToast(`Console history gap: events ${data.from}–${data.to} expired`, 'error');
    } else if (data.type === 'console') {
      const text = data.line as string;
      consoleLines.push(text, (data.level || detectLevel(text)) as ConsoleLine['level'], {
        timestamp: data.timestamp as number,
        sequence: data.sequence as number,
        stream_id: data.stream_id as string,
        source: data.source as ConsoleLine['source'],
        continued: data.continued as boolean,
      });
    }
  }

  function onMetricsMessage(data: Record<string, unknown>) {
    if (data.type === 'metrics') metrics.set(data.data as never);
  }

</script>

{#if checkingAuth}
  <div class="grid min-h-dvh place-items-center">
    <div class="shadow-glow-paldium h-5 w-5 animate-pulse rounded-full bg-primary-500"></div>
  </div>
{:else if isLoginPage}
  {@render children()}
  <ToastContainer />
{:else if $currentUser}
  <div class="flex h-dvh overflow-hidden">
    <!-- Desktop: the collapsible rail. -->
    <div class="hidden h-full shrink-0 md:flex">
      <Sidebar bind:sidebarOpen onlogout={() => { if (confirmDiscardDrafts()) logout(); }} />
    </div>
    <!-- Phones and small tablets: an off-canvas drawer. -->
    {#if mobileNavOpen}
      <div class="fixed inset-0 z-40 bg-black/60 backdrop-blur-sm md:hidden" aria-hidden="true"
           onclick={() => (mobileNavOpen = false)}></div>
      <div class="fixed inset-y-0 left-0 z-50 w-72 max-w-[85vw] shadow-block-lg md:hidden"
           role="dialog" aria-modal="true" aria-label="Navigation" tabindex="-1"
           onkeydown={(e) => { if (e.key === 'Escape') mobileNavOpen = false; }}>
        <Sidebar sidebarOpen={true} mobile onclose={() => (mobileNavOpen = false)} onlogout={() => { if (confirmDiscardDrafts()) logout(); }} />
      </div>
    {/if}
    <div class="flex min-w-0 flex-1 flex-col">
      <header class="border-surface-700/40 bg-surface-900/60 safe-top flex shrink-0 items-center gap-2 border-b px-2 py-1.5 md:hidden">
        <button type="button" onclick={() => (mobileNavOpen = true)} aria-label="Open navigation" class="btn p-2">
          <Menu size={20} />
        </button>
        <span class="heading-gradient text-sm font-extrabold">OmniPal</span>
        {#if $activeInstance}
          <span class="text-muted ml-auto flex min-w-0 items-center gap-2 text-xs">
            <span class="status-dot {$activeInstance.status}"></span>
            <span class="truncate">{$activeInstance.name}</span>
          </span>
        {/if}
      </header>
      <main bind:this={main} class="flex-1 overflow-auto p-3 sm:p-4 md:p-6">
        <div class="mx-auto max-w-7xl animate-fade-in">
          <!-- Scope dialogs, command history, editor drafts and pending actions
               to their original server. Panel-wide pages survive a switch. -->
          {#key panelPage ? null : instance}
            {@render children()}
          {/key}
        </div>
      </main>
    </div>
  </div>
  <ToastContainer />

  {#if showShortcuts}
    <div class="modal-overlay" role="dialog" aria-modal="true" aria-label="Keyboard shortcuts" tabindex="-1"
         onclick={(e) => { if (e.target === e.currentTarget) showShortcuts = false; }}
         onkeydown={(e) => { if (e.key === 'Escape') showShortcuts = false; }}>
      <div class="card modal-panel max-w-md" role="none">
        <h2 class="card-header">Keyboard shortcuts</h2>
        <div class="space-y-2">
          <div class="flex items-center justify-between gap-4 text-sm">
            <span class="flex items-center gap-2"><kbd>?</kbd><span class="text-surface-50">Help</span></span>
            <span class="text-muted text-xs">Toggle this overlay</span>
          </div>
          {#each NAV_SHORTCUTS as s (s.key)}
            <div class="flex items-center justify-between gap-4 text-sm">
              <span class="flex items-center gap-2"><kbd>Ctrl</kbd><kbd>{s.key}</kbd><span class="text-surface-50">{s.label}</span></span>
            </div>
          {/each}
        </div>
        <p class="text-muted mt-4 text-center text-xs">Press ? or click anywhere to close</p>
      </div>
    </div>
  {/if}
{/if}
