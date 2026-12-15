<script lang="ts">
  /**
   * The panel's settings, a tab of the Panel page. Each section is a second
   * tab row with its own URL (`/panel?tab=settings&section=server`). Which
   * sections are offered follows what each one needs: the palette and API
   * keys are everyone's own, the supervisor belongs to the active instance,
   * and every instance's updates with the Steam sign-in need SETTINGS_EDIT.
   */
  import { page } from '$app/state';
  import { userPermissions } from '$stores/auth';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { tabId } from '$lib/urlTabs';
  import { Palette, Server, KeyRound, Info, Download } from '@lucide/svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import AppearanceCard from '$lib/components/settings/AppearanceCard.svelte';
  import SupervisorCard from '$lib/components/settings/SupervisorCard.svelte';
  import AllGameUpdatesPanel from '$lib/components/settings/AllGameUpdatesPanel.svelte';
  import ApiKeysCard from '$lib/components/settings/ApiKeysCard.svelte';
  import AccessCard from '$lib/components/settings/AccessCard.svelte';
  import AppInfoCard from '$lib/components/settings/AppInfoCard.svelte';
  import type { TabItem } from '$components/ui/types';

  type Section = 'appearance' | 'server' | 'updates' | 'security' | 'about';
  const SECTIONS: { id: Section; label: string; icon: TabItem['icon']; allowed: boolean }[] = [
    { id: 'appearance', label: 'Appearance', icon: Palette, allowed: true },
    { id: 'server', label: 'Server', icon: Server, allowed: $activePermissions.includes('SERVER_VIEW') },
    { id: 'updates', label: 'Game Updates', icon: Download, allowed: $userPermissions.includes('SETTINGS_EDIT') },
    { id: 'security', label: 'Security', icon: KeyRound, allowed: true },
    { id: 'about', label: 'About', icon: Info, allowed: true },
  ];
  const sections = $derived<TabItem<Section>[]>(SECTIONS.filter((s) => s.allowed));
  const section = $derived(tabId(page.url, sections, 'section'));

  const canEdit = $derived($activePermissions.includes('SERVER_MANAGE'));
  const canSeePanel = $derived($userPermissions.includes('SETTINGS_VIEW'));
  const canEditSettings = $derived($userPermissions.includes('SETTINGS_EDIT'));
</script>

<div class="flex flex-col gap-4">
  <Tabs tabs={sections} param="section" label="Settings sections" />

  {#if section === 'appearance'}
    <AppearanceCard />
  {:else if section === 'server'}
    {#if !$activeInstance}
      <EmptyState icon={Server} title="No instance selected">
        <p>Create an instance on the Instances page first.</p>
      </EmptyState>
    {:else}
      <div class="space-y-4">
        <a href="/maintenance?tab=updates" class="card hover:border-primary-500/50 flex items-center gap-3 py-3! text-sm">
          <Download size={15} class="text-primary-400 shrink-0" />
          <span><span class="text-surface-50 font-semibold">Game updates</span> <span class="hint">live under Maintenance: builds, Update now, update before start, automatic updates.</span></span>
        </a>
        <SupervisorCard canEdit={canEdit} />
      </div>
    {/if}
  {:else if section === 'updates'}
    <AllGameUpdatesPanel />
  {:else if section === 'security'}
    <div class="space-y-4">
      <ApiKeysCard />
      {#if canSeePanel}
        <AccessCard canEditSettings={canEditSettings} />
      {/if}
    </div>
  {:else}
    <AppInfoCard />
  {/if}
</div>
