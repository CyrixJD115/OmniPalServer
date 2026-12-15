<script lang="ts">
  /**
   * Panel: who may use the panel and what it is allowed to do — accounts,
   * roles, the audit trail and the panel's own settings. Each is a tab with
   * its own URL (`/panel?tab=audit`, `/panel?tab=settings&section=security`).
   * Only a tab the account may see is offered; both panels keep their own
   * toolbars and load lazily when their tab is shown.
   */
  import { page } from '$app/state';
  import { userPermissions } from '$stores/auth';
  import { tabId } from '$lib/urlTabs';
  import { Users as UsersIcon, Shield, ClipboardList, Settings } from '@lucide/svelte';
  import UsersPanel from '$lib/components/users/UsersPanel.svelte';
  import RolesPanel from '$lib/components/users/RolesPanel.svelte';
  import AuditPanel from '$lib/components/panel/AuditPanel.svelte';
  import SettingsPanel from '$lib/components/settings/SettingsPanel.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import type { TabItem } from '$components/ui/types';

  type Tab = 'users' | 'roles' | 'audit' | 'settings';

  const canUsers = $derived($userPermissions.includes('USERS_VIEW'));
  const canAudit = $derived($userPermissions.includes('AUDIT_VIEW'));
  const tabs = $derived<TabItem<Tab>[]>([
    ...(canUsers ? [
      { id: 'users' as const, label: 'Users', icon: UsersIcon },
      { id: 'roles' as const, label: 'Roles', icon: Shield },
    ] : []),
    ...(canAudit ? [{ id: 'audit' as const, label: 'Audit', icon: ClipboardList }] : []),
    // No gate: appearance and API keys are everyone's own, and what the
    // other sections show is decided per section.
    { id: 'settings', label: 'Settings', icon: Settings },
  ]);
  // `/panel?tab=audit`; the first tab the account may see is the bare page.
  const tab = $derived(tabId(page.url, tabs));
</script>

<div class="page">
  <PageHeader title="Panel" subtitle="Accounts on this panel, what each role may do, and the panel's own settings" />

  <Tabs {tabs} param="tab" label="Panel views" />

  {#if tab === 'users'}
    <UsersPanel />
  {:else if tab === 'roles'}
    <RolesPanel />
  {:else if tab === 'audit'}
    <AuditPanel />
  {:else}
    <SettingsPanel />
  {/if}
</div>
