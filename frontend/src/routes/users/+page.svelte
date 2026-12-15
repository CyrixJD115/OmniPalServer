<!-- Users & Roles: one page, two sub-tabs. Both panels keep their own
     toolbars and load lazily when their tab is shown; /roles redirects here
     (to ?tab=roles) so old links keep working. -->
<script lang="ts">
  import { Users as UsersIcon, Shield } from '@lucide/svelte';
  import UsersPanel from '$lib/components/users/UsersPanel.svelte';
  import RolesPanel from '$lib/components/users/RolesPanel.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';

  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';

  const tabs = [
    { id: 'users' as const, label: 'Users', icon: UsersIcon },
    { id: 'roles' as const, label: 'Roles', icon: Shield },
  ];
  // `/users?tab=roles`
  const tab = $derived(tabId(page.url, tabs));
</script>

<div class="page">
  <PageHeader title="Users & Roles" subtitle="Accounts on this panel and what each role may do" />

  <Tabs {tabs} param="tab" label="Users and roles" />

  {#if tab === 'users'}
    <UsersPanel />
  {:else}
    <RolesPanel />
  {/if}
</div>
