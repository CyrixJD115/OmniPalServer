<!-- This page is now a tab of another one; the path stays so old links keep working. -->
<script lang="ts">
  import LegacyRedirect from '$components/layout/LegacyRedirect.svelte';
</script>

<!-- /settings#<section> predates the routes. -->
<LegacyRedirect to="/panel?tab=settings" hashes={{ appearance: '/panel?tab=settings', server: '/panel?tab=settings&section=server', updates: '/panel?tab=settings&section=updates', security: '/panel?tab=settings&section=security', about: '/panel?tab=settings&section=about' }} />