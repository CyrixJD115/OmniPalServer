<script lang="ts">
  import '../app.css';
  import Sidebar from '$components/layout/Sidebar.svelte';
  import ToastContainer from '$components/ui/ToastContainer.svelte';
  import { serverStatus, consoleLines, errorStats, metrics } from '$stores/index';
  import { detectLevel } from '$lib/console';
  import { currentUser, authToken, userPermissions } from '$stores/auth';
  import { onMount, onDestroy } from 'svelte';
  import { api, getToken, setToken, setInstance } from '$lib/api/client';
  import { wsManager } from '$lib/websocket';
  import { addToast } from '$stores/toast';
  import { page } from '$app/stores';
  import { goto } from '$app/navigation';
  import { initShortcuts, registerShortcut } from '$lib/shortcuts';
  import { initTheme } from '$lib/theme';
  import { instances, activeInstanceId, activeInstance, activePermissions, loadInstances, loadHost, refreshInstances } from '$stores/instances';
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
  let connectedToken = '';

  $effect(() => {
    const token = $authToken;
    // A token is optional: with login disabled the backend authenticates
    // every request (including WebSockets) as the owner account.
    if (mounted && $currentUser && !isLoginPage && token !== connectedToken) {
      connectedToken = token;
      void boot();
    }
    if (!token) connectedToken = '';
  });

  // Reconnect instance-scoped streams whenever the active instance changes.
  $effect(() => {
    const id = $activeInstanceId;
    if (mounted && $currentUser && !isLoginPage && connectedInstances !== '') {
      if (id !== connectedInstances) {
        connectedInstances = id;
        void reconnectInstanceStreams();
      }
    }
  });
  let connectedInstances = '';

  const unsubs: Array<() => void> = [];
  // Theme listeners live for the whole page, not the login session: logout()
  // drains `unsubs`, and theme switching must survive a logout → login.
  let themeUnsub: (() => void) | null = null;

  onDestroy(() => {
    for (const unsub of unsubs) unsub();
    unsubs.length = 0;
    themeUnsub?.();
    themeUnsub = null;
    wsManager.disconnectAll();
  });

  // Keeps <html data-theme/data-mode> in sync with the persisted preference
  // (app.html already applied the saved values before first paint).
  themeUnsub = initTheme();

  function logout() {
    localStorage.removeItem('op_token');
    localStorage.removeItem('op_user');
    setToken('');
    instances.set([]);
    connectedInstances = '';
    consoleLines.clear();
    errorStats.set([]);
    metrics.set(null);
    currentUser.set(null as any);
    authToken.set('');
    for (const unsub of unsubs) unsub();
    unsubs.length = 0;
    wsManager.disconnectAll();
    goto('/login');
  }

  let showShortcuts = $state(false);

  /** The Ctrl+<digit> page shortcuts; the help overlay lists the same rows. */
  const NAV_SHORTCUTS = [
    { key: '1', path: '/', label: 'Dashboard' },
    { key: '2', path: '/console', label: 'Console' },
    { key: '3', path: '/files?tab=settings', label: 'World Settings' },
    { key: '4', path: '/maintenance', label: 'Backups' },
    { key: '5', path: '/players', label: 'Players' },
    { key: '6', path: '/?tab=performance', label: 'Performance' },
  ];

  onMount(async () => {
    const cleanup = initShortcuts();
    if (cleanup) unsubs.push(cleanup);

    registerShortcut({ key: '?', description: 'Toggle this overlay', handler: () => showShortcuts = !showShortcuts });
    for (const s of NAV_SHORTCUTS) {
      registerShortcut({ key: s.key, ctrl: true, description: s.label, handler: () => goto(s.path) });
    }

    const finish = () => { checkingAuth = false; mounted = true; };

    // Public endpoint: tells us whether a login is even required.
    let panel: { login_enabled: boolean } | null = null;
    try { panel = await api.getPanelSettings(); } catch { /* backend still starting */ }
    loginDisabled = panel?.login_enabled === false;

    // Restore the saved credentials BEFORE any authenticated fetch: the
    // instance listing used to run unauthenticated here, 401, and its failure
    // handler reset the persisted instance scope to 'default' — clobbering
    // the user's selection on every page reload.
    const savedToken = typeof localStorage !== 'undefined' ? localStorage.getItem('op_token') || '' : '';
    const savedUser = typeof localStorage !== 'undefined' ? localStorage.getItem('op_user') || '' : '';
    if (savedToken) {
      setToken(savedToken);
      authToken.set(savedToken);
    }

    // Reconcile the persisted instance scope against the real list: a
    // selection pointing at a renamed/deleted instance must land on a scope
    // that exists (loadInstances applies fallbackInstanceId()). When the
    // listing fails (backend still booting) the persisted scope is KEPT —
    // the client already sends it as X-Instance, and post-auth boot()
    // reconciles again once the list is actually available.
    try {
      await loadInstances();
    } catch { /* backend still starting — keep the persisted scope */ }

    if (savedToken) {
      if (savedUser) {
        try {
          currentUser.set(JSON.parse(savedUser));
        } catch { /* ignore */ }
      }
      // Quick retries while the backend finishes booting (250ms steps).
      for (let attempt = 0; attempt < 40; attempt++) {
        try {
          const user = await api.getMe();
          currentUser.set(user as any);
          localStorage.setItem('op_user', JSON.stringify(user));
          finish();
          return;
        } catch {
          if (attempt < 39) await new Promise(r => setTimeout(r, 250));
        }
      }
      logout();
    } else if (panel && panel.login_enabled === false) {
      // Login is disabled: the backend serves every request as Admin.
      try {
        const user = await api.getMe();
        currentUser.set(user as any);
        localStorage.setItem('op_user', JSON.stringify(user));
        finish();
        if ($page.url.pathname === '/login') goto('/');
        return;
      } catch { /* fall through to the login page */ }
    }
    finish();
    if (!$currentUser && !isLoginPage) {
      goto('/login');
    }
  });

  $effect(() => {
    if (loginDisabled && isLoginPage) goto('/');
  });
  let loginDisabled = $state(false);

  async function boot() {
    try {
      await loadInstances();
    } catch { /* backend might not be up yet */ }
    connectedInstances = $activeInstanceId;
    await reconnectInstanceStreams();
    void loadHost();
    // Keep instance statuses fresh for the switcher without a page reload.
    const poll = setInterval(() => void refreshInstances(), 8000);
    unsubs.push(() => clearInterval(poll));
  }

  /** Point every live stream at the active instance. */
  async function reconnectInstanceStreams() {
    for (const unsub of unsubs.splice(0)) unsub();
    wsManager.disconnectAll();
    consoleLines.clear();
    try {
      const status = await api.getServerStatus();
      serverStatus.set(status);
    } catch { /* instance might not be reachable yet */ }
    // The WebSocket manager appends a fresh short-lived download token.
    const instance = $activeInstanceId || '';
    const query = `instance=${encodeURIComponent(instance)}`;
    // Instance-scoped: ownership or an access entry counts even when the
    // global role does not list the permission.
    if ($activePermissions.includes('CONSOLE_VIEW')) unsubs.push(wsManager.connect(`/api/v1/console/ws?${query}`, onConsoleMessage));
    if ($activePermissions.includes('SERVER_VIEW')) unsubs.push(wsManager.connect(`/api/v1/performance/ws?${query}`, onMetricsMessage));
  }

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

  let isLoginPage = $derived($page.url.pathname === '/login');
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
      <Sidebar bind:sidebarOpen onlogout={logout} />
    </div>
    <!-- Phones and small tablets: an off-canvas drawer. -->
    {#if mobileNavOpen}
      <div class="fixed inset-0 z-40 bg-black/60 backdrop-blur-sm md:hidden" aria-hidden="true"
           onclick={() => (mobileNavOpen = false)}></div>
      <div class="fixed inset-y-0 left-0 z-50 w-72 max-w-[85vw] shadow-block-lg md:hidden"
           role="dialog" aria-modal="true" aria-label="Navigation" tabindex="-1"
           onkeydown={(e) => { if (e.key === 'Escape') mobileNavOpen = false; }}>
        <Sidebar sidebarOpen={true} mobile onclose={() => (mobileNavOpen = false)} onlogout={logout} />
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
      <main class="flex-1 overflow-auto p-3 sm:p-4 md:p-6">
        <div class="mx-auto max-w-7xl animate-fade-in">
          {@render children()}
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
