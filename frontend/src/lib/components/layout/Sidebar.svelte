<script lang="ts">
  import { page } from '$app/stores';
  import { serverStatus } from '$stores/index';
  import { currentUser, userPermissions } from '$stores/auth';
  import { instances, activeInstanceId, activeInstance, switchInstance } from '$stores/instances';
  import {
    LayoutDashboard, Terminal, FileCode, HardDrive, Package, Globe,
    UserCog, FileText, BarChart3, Settings, ChevronLeft, LogOut,
    Layers, ChevronsUpDown, X, ShieldCheck, Users, CalendarClock, ClipboardList, Download,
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

  // Grouped nav: three labeled sections instead of a flat list.
  // Groups whose items are all permission-hidden collapse away entirely.
  interface NavItem {
    href: string;
    icon: LucideIcon;
    label: string;
    perm: string;
    /** Only a global (role) grant counts, never an instance access entry. */
    global?: boolean;
  }
  const navGroups: { label: string; items: NavItem[] }[] = [
    {
      label: 'Server',
      items: [
        { href: '/', icon: LayoutDashboard, label: 'Dashboard', perm: '' },
        { href: '/instances', icon: Layers, label: 'Instances', perm: '' },
        { href: '/console', icon: Terminal, label: 'Console', perm: 'CONSOLE_VIEW' },
        { href: '/properties', icon: FileCode, label: 'World Settings', perm: 'PROPERTIES_VIEW' },
        { href: '/files', icon: FileText, label: 'Files', perm: 'FILES_VIEW' },
        { href: '/backups', icon: HardDrive, label: 'Backups', perm: 'BACKUPS_VIEW' },
        { href: '/restarts', icon: CalendarClock, label: 'Restart Schedule', perm: 'SERVER_VIEW' },
        { href: '/updates', icon: Download, label: 'Game Updates', perm: 'SERVER_VIEW' },
        { href: '/players', icon: Users, label: 'Players', perm: 'PLAYERS_VIEW' },
        { href: '/saves', icon: Globe, label: 'Saves', perm: '' },
        { href: '/performance', icon: BarChart3, label: 'Performance', perm: '' },
      ],
    },
    {
      label: 'Content',
      items: [
        { href: '/mods', icon: Package, label: 'Mods', perm: 'MODS_VIEW' },
        // Only while the active instance has the anti-cheat mod installed.
        { href: '/paldefender', icon: ShieldCheck, label: 'PalDefender', perm: 'MODS_VIEW' },
      ],
    },
    {
      label: 'Panel',
      items: [
        { href: '/users', icon: UserCog, label: 'Users & Roles', perm: 'USERS_VIEW' },
        { href: '/audit', icon: ClipboardList, label: 'Audit', perm: 'AUDIT_VIEW' },
        // Every instance's updates and the Steam sign-in: a global grant only.
        { href: '/settings/updates', icon: Download, label: 'All Game Updates', perm: 'SETTINGS_EDIT', global: true },
        // No gate: appearance and API keys are everyone's own, and what the
        // other sections show is decided per section.
        { href: '/settings', icon: Settings, label: 'Settings', perm: '' },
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
   *  instance's data it then shows is decided per page. */
  function canAccess(perm: string, global = false): boolean {
    if (!perm) return true;
    if (global) return $userPermissions.includes(perm);
    return $userPermissions.includes(perm) || $instances.some((i) => i.permissions?.includes(perm));
  }

  /** The anti-cheat's pages exist only for an instance that has the mod. */
  function paldefenderInstalled(): boolean {
    return $activeInstance?.paldefender?.installed === true;
  }

  /** A section stays highlighted on all of its sub-pages. */
  const matches = (href: string) => currentPath === href || (href !== '/' && currentPath.startsWith(`${href}/`));
  /** The most specific matching item wins (/settings/updates over /settings). */
  function isActive(href: string): boolean {
    if (!matches(href)) return false;
    return !navGroups.some((g) => g.items.some((i) => i.href.length > href.length && i.href.startsWith(href) && matches(i.href)));
  }

  const groups = $derived(
    navGroups
      .map((group) => ({ ...group, items: group.items.filter((item) => canAccess(item.perm, item.global) && (item.href !== '/paldefender' || paldefenderInstalled())) }))
      .filter((group) => group.items.length > 0),
  );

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
    {#each groups as group (group.label)}
      <div class="nav-group-label">{group.label}</div>
      {#each group.items as item (item.href)}
        <a href={item.href} class="nav-link nav-link-{isActive(item.href) ? 'active' : 'inactive'}"
           title={item.label} aria-current={isActive(item.href) ? 'page' : undefined} onclick={() => mobile && onclose?.()}>
          
          <item.icon size={16} class="shrink-0" />
          <span class="sidebar-label truncate">{item.label}</span>
        </a>
      {/each}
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
