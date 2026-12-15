<script lang="ts">
  /**
   * Mods: what is installed in the server files — UE4SS script mods, logic
   * (.pak) mods and native/proxy DLL mods. The kinds are tabs
   * (`/mods?kind=logic`).
   */
  import ModsPanel from '$lib/components/mods/ModsPanel.svelte';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { Puzzle } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  const allowed = $derived($activePermissions.includes('MODS_VIEW'));
</script>

<div class="page">
  <PageHeader title="Mods" subtitle={$activeInstance?.name} />

  {#if !allowed}
    <EmptyState icon={Puzzle} title="Nothing to show here">
      <p>You need <code>MODS_VIEW</code> on this instance.</p>
    </EmptyState>
  {:else}
    <ModsPanel />
  {/if}
</div>
