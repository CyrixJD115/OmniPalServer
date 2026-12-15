<script lang="ts">
  import { page } from '$app/stores';
  import { untrack } from 'svelte';
  import { serverStatus } from '$stores/index';
  import { currentUser, userPermissions } from '$stores/auth';
  import { instances, activeInstanceId, activeInstance, switchInstance } from '$stores/instances';
  import {
    LayoutDashboard, Terminal, FileText, Settings, ChevronLeft, ChevronDown, LogOut,
    Layers, ChevronsUpDown, X, ShieldCheck, Users, Wrench, Package,
  } from '@lucide/svelte';
  import type { LucideIcon } from '$components/ui/types';
  import ThemeMenu from '$components/ui/ThemeMenu.svelte';

  let { sidebarOpen = $bindable(true), mobile = false, onclose, onlogout }: {
    sidebarOpen?: boolean;
    /** Rendered as the phone drawer: full labels, a close button instead of collapse. */
    mobile?: boolean;
    onclose?: () => void;
    onlogout?: () => void;
  } = $props();

  // Grouped nav: three categories, each of which folds its pages away. A page
  // with several views is one entry; its views are tabs with their own URLs
  // (`/console?tab=ue4ss`). A category whose pages are all permission-hidden
  // folds away entirely.
  interface NavItem {
    href: string;
    icon: LucideIcon;
    label: string;
    /** Any of these on the role, or on any instance this account is on. */
    perms: string[];
    /** Only a global (role) grant counts, never an instance access entry. */
    global?: boolean;
    /** Only while the active instance has the anti-cheat mod installed. */
    paldefender?: boolean;
  }
  const navGroups: { id: string; label: string; items: NavItem[] }[] = [
    {
      id: 'server',
      label: 'Server',
      items: [
        { href: '/', icon: LayoutDashboard, label: 'Dashboard', perms: [] },
        { href: '/instances', icon: Layers, label: 'Instances', perms: [] },
        { href: '/console', icon: Terminal, label: 'Console', perms: ['CONSOLE_VIEW'] },
        { href: '/players', icon: Users, label: 'Players', perms: ['PLAYERS_VIEW'] },
      ],
    },
    {
      id: 'content',
      label: 'Content',
      items: [
        { href: '/files', icon: FileText, label: 'Files', perms: ['FILES_VIEW', 'PROPERTIES_VIEW'] },
        { href: '/mods', icon: Package, label: 'Mods', perms: ['MODS_VIEW'] },
        { href: '/paldefender', icon: ShieldCheck, label: 'PalDefender', perms: ['MODS_VIEW'], paldefender: true },
      ],
    },
    {
      id: 'management',
      label: 'Management',
      items: [
        // No gate: backups were never gated, and each tab decides what it shows.
        { href: '/maintenance', icon: Wrench, label: 'Maintenance', perms: [] },
        { href: '/panel', icon: Settings, label: 'Panel', perms: [] },
      ],
    },
  ];

  let currentPath = $state('/');
  $effect(() => { currentPath = $page.url.pathname; });

  let root = $state<HTMLElement | null>(null);
  // A short viewport scrolls the nav; keep the page the user is on in view.
  $effect(() => {
    currentPath;
    const id = requestAnimationFrame(() => root?.querySelector('[aria-current="page"]')?.scrollIntoView({ block: 'nearest' }));
    return () => cancelAnimationFrame(id);
  });

  /** A page is offered when the account may use it somewhere: through its
   *  global role, or on any instance it owns or is shared on. Which
   *  instance's data it then shows is decided per page, and so are its tabs. */
  function canAccess(perms: string[], global = false): boolean {
    if (perms.length === 0) return true;
    const has = (p: string) => global ? $userPermissions.includes(p) : $userPermissions.includes(p) || $instances.some((i) => i.permissions?.includes(p));
    return perms.some(has);
  }

  const shown = (item: NavItem) => canAccess(item.perms, item.global) && (!item.paldefender || $activeInstance?.paldefender?.installed === true);

  /** A section stays highlighted on all of its sub-pages. */
  const matches = (href: string) => currentPath === href || (href !== '/' && currentPath.startsWith(`${href}/`));
  /** The most specific matching item wins, were two ever to overlap. */
  function isActive(href: string): boolean {
    if (!matches(href)) return false;
    return !navGroups.some((g) => g.items.some((i) => i.href.length > href.length && i.href.startsWith(href) && matches(i.href)));
  }

  const groups = $derived(
    navGroups
      .map((group) => ({ ...group, items: group.items.filter(shown) }))
      .filter((group) => group.items.length > 0),
  );

  // ── Folding categories ────────────────────────────────────────────────
  // Every category starts open; the ones the user closed are remembered
  // between visits. The icon rail shows every page, so folding is moot there.
  const CLOSED_KEY = 'omnipal.nav-closed';
  function readClosed(): string[] {
    try {
      const raw = typeof localStorage === 'undefined' ? null : localStorage.getItem(CLOSED_KEY);
      const list = raw ? JSON.parse(raw) : [];
      return Array.isArray(list) ? list.filter((id) => typeof id === 'string') : [];
    } catch {
      return [];
    }
  }
  let closed = $state<string[]>(readClosed());
  $effect(() => {
    if (typeof localStorage !== 'undefined') localStorage.setItem(CLOSED_KEY, JSON.stringify(closed));
  });

  const isExpanded = (id: string) => !sidebarOpen || !closed.includes(id);
  function toggle(id: string) {
    closed = closed.includes(id) ? closed.filter((g) => g !== id) : [...closed, id];
  }

  // Arriving on a page opens its category. Closing the category you are
  // already in stays closed, so this only acts when the page's category
  // changes: `closed` is read and written untracked.
  let openedFor = '';
  $effect(() => {
    const id = groups.find((g) => g.items.some((i) => matches(i.href)))?.id ?? '';
    if (id === openedFor) return;
    openedFor = id;
    untrack(() => {
      if (closed.includes(id)) closed = closed.filter((g) => g !== id);
    });
  });

  const roleLabel = $derived(
    ($currentUser?.roles?.length ? $currentUser.roles.join(' · ') : $currentUser?.role) ?? '',
  );
</script>

<aside bind:this={root} class="{mobile ? 'sidebar-skin w-full' : 'sidebar ' + (sidebarOpen ? '' : 'collapsed')} h-full flex flex-col">
  <div class="flex shrink-0 items-center justify-between gap-2 border-b border-surface-700/40 px-4 py-3.5">
    {#if mobile}
      <span class="heading-gradient text-sm font-extrabold tracking-wide">OmniPal</span>
      <button type="button" onclick={() => onclose?.()} class="btn btn-ghost btn-icon" aria-label="Close navigation">
        <X size={18} />
      </button>
    {:else}
      {#if sidebarOpen}
        <a href="/" class="flex min-w-0 items-center gap-2.5" title="OmniPal">
          <img src="/gem.png" alt="" width={22} height={22} class="h-5.5 w-5.5 shrink-0 object-contain" />
          <span class="heading-gradient truncate text-sm font-extrabold tracking-wide">OmniPal</span>
        </a>
      {/if}
      <button type="button" onclick={() => (sidebarOpen = !sidebarOpen)} class="btn btn-ghost btn-icon" aria-label={sidebarOpen ? 'Collapse sidebar' : 'Expand sidebar'}>
        <ChevronLeft size={16} class={!sidebarOpen ? 'rotate-180' : ''} />
      </button>
    {/if}
  </div>

  {#if sidebarOpen && $currentUser}
    <!-- User info -->
    <div class="flex shrink-0 items-center gap-2.5 border-b border-surface-700/30 px-4 py-3">
      <span class="bg-primary-500/15 border-primary-500/40 text-primary-300 grid h-8 w-8 shrink-0 place-items-center rounded-full border text-xs font-bold uppercase">
        {($currentUser.display_name || $currentUser.username || '?').slice(0, 1)}
      </span>
      <div class="min-w-0">
        <p class="text-surface-50 truncate text-sm font-medium">{$currentUser.display_name}</p>
        <p class="text-muted truncate text-xs">{roleLabel}</p>
      </div>
    </div>
  {/if}

  {#if sidebarOpen && $instances.length > 0}
    <!-- Instance switcher -->
    <div class="shrink-0 border-b border-surface-700/30 px-3 py-3">
      <p class="nav-group-label mt-0! mb-1.5!">Instance</p>
      <div class="relative">
        <select
          class="input w-full cursor-pointer appearance-none pr-8 text-xs"
          value={$activeInstanceId}
          onchange={(e) => switchInstance((e.currentTarget as HTMLSelectElement).value)}
          aria-label="Active instance">
          {#each $instances as i (i.id)}
            <option value={i.id}>{i.name}</option>
          {/each}
        </select>
        <ChevronsUpDown size={12} class="text-muted pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2" />
      </div>
      {#if $activeInstance}
        <div class="mt-2 flex items-center gap-2 px-1">
          <span class="status-dot {$activeInstance.status}"></span>
          <span class="text-surface-300 truncate text-xs">{$activeInstance.status} · port {$activeInstance.port}</span>
        </div>
      {/if}
      <a href="/instances" class="text-primary-400 hover:text-primary-200 mt-1.5 flex items-center gap-1.5 px-1 text-xs transition-colors">
        <Layers size={12} /> Manage instances
      </a>
    </div>
  {/if}

  <nav class="min-h-0 flex-1 overflow-y-auto py-2" aria-label="Main">
    {#each groups as group (group.id)}
      <button type="button" class="nav-group-label nav-group-toggle" onclick={() => toggle(group.id)}
              aria-expanded={isExpanded(group.id)}>
        <span>{group.label}</span>
        <ChevronDown size={12} class={isExpanded(group.id) ? '' : '-rotate-90'} />
      </button>
      {#if isExpanded(group.id)}
        {#each group.items as item (item.href)}
          <a href={item.href} class="nav-link nav-link-{isActive(item.href) ? 'active' : 'inactive'}"
             title={item.label} aria-current={isActive(item.href) ? 'page' : undefined} onclick={() => mobile && onclose?.()}>
            <item.icon size={16} class="shrink-0" />
            <span class="sidebar-label truncate">{item.label}</span>
          </a>
        {/each}
      {/if}
    {/each}
  </nav>

  <div class="shrink-0 space-y-0.5 border-t border-surface-700/30 p-2">
    {#if sidebarOpen}
      <div class="mb-1 flex items-center gap-2.5 px-3 py-1" title="Server status">
        <span class="status-dot {$serverStatus.status}"></span>
        <span class="text-xs font-semibold tracking-wider uppercase {$serverStatus.status === 'running' ? 'text-success-300' : $serverStatus.status === 'crashed' ? 'text-error-300' : 'text-surface-300'}">
          {$serverStatus.status}
        </span>
      </div>
    {:else}
      <div class="mb-1 flex justify-center py-1" title="Server {$serverStatus.status}">
        <span class="status-dot {$serverStatus.status}"></span>
      </div>
    {/if}
    <ThemeMenu label={sidebarOpen ? 'Theme' : ''} />
    <button type="button" onclick={onlogout} class="nav-link nav-link-inactive w-full" title="Disconnect">
      <LogOut size={16} class="shrink-0" />
      {#if sidebarOpen}<span class="sidebar-label truncate">Disconnect</span>{/if}
    </button>
  </div>
</aside>
