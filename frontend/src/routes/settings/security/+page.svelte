<script lang="ts">
  /** API keys (your own) and, for panel settings holders, the sign-in switch. */
  import { userPermissions } from '$stores/auth';
  import AccessCard from '$lib/components/settings/AccessCard.svelte';
  import ApiKeysCard from '$lib/components/settings/ApiKeysCard.svelte';

  const canSeePanel = $derived($userPermissions.includes('SETTINGS_VIEW'));
  const canEditSettings = $derived($userPermissions.includes('SETTINGS_EDIT'));
</script>

<ApiKeysCard />
{#if canSeePanel}
  <AccessCard {canEditSettings} />
{/if}
