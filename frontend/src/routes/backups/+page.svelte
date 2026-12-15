<!-- This page is now a tab of another one; the path stays so old links keep working. -->
<script lang="ts">
  import LegacyRedirect from '$components/layout/LegacyRedirect.svelte';
</script>

<!-- Schedule and Hooks are the Automation tab; "Back up now" is a button and the activity log sits on the Backups tab. -->
<LegacyRedirect to="/maintenance" tabs={{ saves: '/maintenance?tab=saves', schedule: '/maintenance?tab=automation', hooks: '/maintenance?tab=automation' }} />
