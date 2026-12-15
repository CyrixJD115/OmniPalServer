<script lang="ts">
  /**
   * Maintenance: the recurring care of this instance — its backups and save
   * worlds, what the panel does on its own (the backup schedule with its
   * hooks, the restart schedule) and its game build (installed vs latest,
   * update now). Each is a tab with its own URL. Every instance at once and
   * the panel-wide Steam sign-in are under Panel › Settings › Game Updates.
   */
  import { page } from '$app/state';
  import { activeInstance } from '$stores/instances';
  import { userPermissions } from '$stores/auth';
  import { tabId } from '$lib/urlTabs';
  import { Archive, CalendarClock, Download, Globe, Server, ShieldCheck, Workflow } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import BackupsPanel from '$lib/components/backups/BackupsPanel.svelte';
  import AutomationPanel from '$lib/components/backups/AutomationPanel.svelte';
  import SavesPanel from '$lib/components/saves/SavesPanel.svelte';
  import RestartSchedulePanel from '$lib/components/restarts/RestartSchedulePanel.svelte';
  import GameUpdatesCard from '$lib/components/settings/GameUpdatesCard.svelte';
  import type { TabItem } from '$components/ui/types';

  type Tab = 'backups' | 'saves' | 'automation' | 'restarts' | 'updates';
  const TABS: TabItem<Tab>[] = [
    { id: 'backups', label: 'Backups', icon: Archive },
    { id: 'saves', label: 'Saves', icon: Globe },
    { id: 'automation', label: 'Automation', icon: Workflow },
    { id: 'restarts', label: 'Restart Schedule', icon: CalendarClock },
    { id: 'updates', label: 'Game Updates', icon: Download },
  ];
  // `/maintenance?tab=updates`; the backups are the bare page.
  const tab = $derived(tabId(page.url, TABS));

  const canEdit = $derived(!!$activeInstance?.permissions?.includes('SERVER_MANAGE'));
  const isAdmin = $derived($userPermissions.includes('SETTINGS_EDIT'));
</script>

<div class="page">
  <PageHeader title="Maintenance" subtitle={$activeInstance?.name}>
    {#snippet actions()}
      {#if tab === 'updates' && isAdmin}
        <a href="/panel?tab=settings&section=updates" class="btn btn-neutral btn-sm gap-2"><ShieldCheck size={12} /> All instances &amp; Steam sign-in</a>
      {/if}
    {/snippet}
  </PageHeader>

  <Tabs tabs={TABS} param="tab" label="Maintenance views" />

  {#if !$activeInstance}
    <EmptyState icon={Server} title="No instance selected">
      <p>Create an instance on the Instances page first.</p>
    </EmptyState>
  {:else if tab === 'backups'}
    <BackupsPanel />
  {:else if tab === 'saves'}
    <SavesPanel />
  {:else if tab === 'automation'}
    <AutomationPanel />
  {:else if tab === 'restarts'}
    <RestartSchedulePanel />
  {:else}
    {#key $activeInstance.id}
      <GameUpdatesCard {canEdit} />
    {/key}
  {/if}
</div>
