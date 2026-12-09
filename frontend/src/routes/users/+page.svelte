<!-- Users & Roles: one page, two sub-tabs. Both panels keep their own
     toolbars and load lazily when their tab is shown; /roles redirects here
     with #roles so old links keep working. -->
<script lang="ts">
  import { Users as UsersIcon, Shield } from '@lucide/svelte';
  import UsersPanel from '$lib/components/users/UsersPanel.svelte';
  import RolesPanel from '$lib/components/users/RolesPanel.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';

  let tab = $state<'users' | 'roles'>(initial());

  function initial(): 'users' | 'roles' {
    if (typeof location !== 'undefined' && location.hash === '#roles') return 'roles';
    return 'users';
  }

  function pick(next: 'users' | 'roles') {
    tab = next;
    if (typeof history !== 'undefined') {
      history.replaceState(null, '', next === 'roles' ? '#roles' : '#users');
    }
  }

</script>

<div class="page">
  <PageHeader title="Users & Roles" subtitle="Accounts on this panel and what each role may do" />

  <Tabs
    tabs={[
      { id: 'users', label: 'Users', icon: UsersIcon },
      { id: 'roles', label: 'Roles', icon: Shield },
    ]}
    bind:value={tab}
    label="Users and roles"
  />

  {#if tab === 'users'}
    <UsersPanel />
  {:else}
    <RolesPanel />
  {/if}
</div>
