<script lang="ts">
  /** The active instance's supervisor: crash recovery and the stop ladder. */
  import { activeInstance, activePermissions } from '$stores/instances';
  import { Server } from '@lucide/svelte';
  import SupervisorCard from '$lib/components/settings/SupervisorCard.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  const canEdit = $derived($activePermissions.includes('SERVER_MANAGE'));
</script>

{#if !$activeInstance}
  <EmptyState icon={Server} title="No instance selected">
    <p>Create an instance on the Instances page first.</p>
  </EmptyState>
{:else}
  <SupervisorCard {canEdit} />
{/if}
