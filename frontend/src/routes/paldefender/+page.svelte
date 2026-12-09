<script lang="ts">
  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  import OverviewPanel from '$lib/components/paldefender/OverviewPanel.svelte';

  const overview = getContext<OverviewStore>(OVERVIEW_KEY);
</script>

{#if $overview}
  <OverviewPanel overview={$overview} />
{/if}
