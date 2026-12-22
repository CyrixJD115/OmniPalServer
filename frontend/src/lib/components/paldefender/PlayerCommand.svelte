<script lang="ts">
  import { goto } from '$app/navigation';
  import { activeInstance, activePermissions } from '$stores/instances';
  import { TerminalSquare } from '@lucide/svelte';

  let { player }: { player: string | null | undefined } = $props();

  function open() {
    if (!player || !$activeInstance) return;
    // Keep the player out of the URL. Restoring this history entry on
    // another instance must never prefill a command for the previous one.
    void goto('/paldefender/commands', { state: { player, instance: $activeInstance.id } });
  }
</script>

{#if player && player !== 'None' && $activeInstance?.paldefender?.installed && $activePermissions.includes('MODS_VIEW')}
  <button type="button" class="btn btn-ghost btn-icon text-primary-300" onclick={open}
          title="Build PalDefender command" aria-label="Build command for {player}">
    <TerminalSquare size={14} />
  </button>
{/if}
