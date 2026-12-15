<script lang="ts">
  /**
   * Settings, one section per route so links and reloads land on the same
   * place. Which sections are offered follows what each one needs: the
   * palette and API keys are everyone's own, the supervisor belongs to the
   * active instance, the panel-wide sign-in switch needs SETTINGS_VIEW, and
   * every instance's updates with the Steam sign-in need SETTINGS_EDIT.
   */
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/stores';
  import { userPermissions } from '$stores/auth';
  import { activePermissions } from '$stores/instances';
  import { Palette, Server, KeyRound, Info, Download } from '@lucide/svelte';
  import type { LucideIcon } from '$components/ui/types';

  let { children }: { children: import('svelte').Snippet } = $props();

  const SECTIONS: { id: string; label: string; icon: LucideIcon; hint: string; perm: 'none' | 'instance:SERVER_VIEW' | 'panel:SETTINGS_VIEW' | 'panel:SETTINGS_EDIT' }[] = [
    { id: '', label: 'Appearance', icon: Palette, hint: 'Palette, density, size', perm: 'none' },
    { id: 'server', label: 'Server', icon: Server, hint: 'Crash recovery, timeouts', perm: 'instance:SERVER_VIEW' },
    { id: 'updates', label: 'Game Updates', icon: Download, hint: 'Steam sign-in, all instances', perm: 'panel:SETTINGS_EDIT' },
    { id: 'security', label: 'Security', icon: KeyRound, hint: 'API keys, sign-in', perm: 'none' },
    { id: 'about', label: 'About', icon: Info, hint: 'Panel information', perm: 'none' },
  ];
  const allowed = (perm: string) =>
    perm === 'none' || (perm.startsWith('instance:') ? $activePermissions.includes(perm.slice(9)) : $userPermissions.includes(perm.slice(6)));
  const sections = $derived(SECTIONS.filter((s) => allowed(s.perm)));

  // `/settings#server` and friends predate the routes.
  onMount(() => {
    const fromHash = location.hash.slice(1);
    if (sections.some((s) => s.id === fromHash) && fromHash !== '') goto(`/settings/${fromHash}`, { replaceState: true });
  });
</script>

<div class="page">
  <h1 class="heading-gradient text-xl leading-tight font-bold">Settings</h1>
  <div class="grid grid-cols-1 items-start gap-4 lg:grid-cols-[13rem_minmax(0,1fr)]">
    <nav class="bg-surface-900/40 border-surface-700/40 flex gap-1 overflow-x-auto rounded border p-1.5 lg:sticky lg:top-0 lg:flex-col" aria-label="Settings sections">
      {#each sections as s (s.label)}
        {@const href = s.id ? `/settings/${s.id}` : '/settings'}
        {@const active = $page.url.pathname.replace(/\/$/, '') === href}
        <a {href} class="section-nav-link shrink-0 w-auto! lg:w-full!" aria-current={active ? 'page' : undefined}>
          <s.icon size={16} class="shrink-0" />
          <span class="min-w-0">
            <span class="block truncate">{s.label}</span>
            <span class="section-nav-hint hidden lg:block truncate">{s.hint}</span>
          </span>
        </a>
      {/each}
    </nav>

    <div class="min-w-0 space-y-4">
      {@render children()}
    </div>
  </div>
</div>
