<script lang="ts">
  /** The active instance's supervisor (crash recovery, the stop ladder).
   *  Its game-build updates have their own page, /updates. */
  import { activeInstance, activePermissions } from '$stores/instances';
  import { Download, Server } from '@lucide/svelte';
  import SupervisorCard from '$lib/components/settings/SupervisorCard.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  const canEdit = $derived($activePermissions.includes('SERVER_MANAGE'));
</script>

{#if !$activeInstance}
  <EmptyState icon={Server} title="No instance selected">
    <p>Create an instance on the Instances page first.</p>
  </EmptyState>
{:else}
  <div class="space-y-4">
    <a href="/updates" class="card hover:border-primary-500/50 flex items-center gap-3 py-3! text-sm">
      <Download size={15} class="text-primary-400 shrink-0" />
      <span><span class="text-surface-50 font-semibold">Game updates</span> <span class="hint">moved to their own page: builds, Update now, update before start, automatic updates.</span></span>
    </a>
    <SupervisorCard {canEdit} />
  </div>
{/if}
