<script lang="ts">
  /**
   * Game Updates for the active instance only: installed vs latest build,
   * the last update, Update now (the dialog picks the Steam login and shows
   * QR / Steam Guard prompts), and the update policy. Every instance at once
   * and the panel-wide Steam sign-in live under Settings › Game Updates, for
   * panel administrators.
   */
  import { activeInstance } from '$stores/instances';
  import { userPermissions } from '$stores/auth';
  import { Server, ShieldCheck } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import GameUpdatesCard from '$lib/components/settings/GameUpdatesCard.svelte';

  const canEdit = $derived(!!$activeInstance?.permissions?.includes('SERVER_MANAGE'));
  const isAdmin = $derived($userPermissions.includes('SETTINGS_EDIT'));
</script>

<div class="page">
  <PageHeader title="Game Updates" subtitle={$activeInstance ? `for ${$activeInstance.name}` : ''}>
    {#snippet actions()}
      {#if isAdmin}
        <a href="/settings/updates" class="btn btn-neutral btn-sm gap-2"><ShieldCheck size={12} /> All instances & Steam sign-in</a>
      {/if}
    {/snippet}
  </PageHeader>

  {#if !$activeInstance}
    <EmptyState icon={Server} title="No instance selected">
      <p>Create an instance on the Instances page first.</p>
    </EmptyState>
  {:else}
    {#key $activeInstance.id}
      <GameUpdatesCard {canEdit} />
    {/key}
  {/if}
</div>
