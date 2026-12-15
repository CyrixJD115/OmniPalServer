<script lang="ts">
  /** The active instance's supervisor (crash recovery, the stop ladder) and
   *  its game-build updates. */
  import { activeInstance, activePermissions } from '$stores/instances';
  import { Server } from '@lucide/svelte';
  import SupervisorCard from '$lib/components/settings/SupervisorCard.svelte';
  import GameUpdatesCard from '$lib/components/settings/GameUpdatesCard.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  const canEdit = $derived($activePermissions.includes('SERVER_MANAGE'));
</script>

{#if !$activeInstance}
  <EmptyState icon={Server} title="No instance selected">
    <p>Create an instance on the Instances page first.</p>
  </EmptyState>
{:else}
  <div class="space-y-4">
    <GameUpdatesCard {canEdit} />
    <SupervisorCard {canEdit} />
  </div>
{/if}
