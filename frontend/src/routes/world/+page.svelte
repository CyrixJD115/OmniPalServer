<!-- The World page was folded into Files (settings) and the Dashboard (performance); the path stays so links keep working. -->
<script lang="ts">
  import LegacyRedirect from '$components/layout/LegacyRedirect.svelte';
</script>

<LegacyRedirect to="/files?tab=settings" tabs={{ performance: '/?tab=performance' }} />
