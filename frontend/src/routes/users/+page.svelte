<!-- This page is now a tab of another one; the path stays so old links keep working. -->
<script lang="ts">
  import LegacyRedirect from '$components/layout/LegacyRedirect.svelte';
</script>

<!-- /users#roles and /users#users predate the routes. -->
<LegacyRedirect to="/panel?tab=users" hashes={{ roles: '/panel?tab=roles', users: '/panel?tab=users' }} />