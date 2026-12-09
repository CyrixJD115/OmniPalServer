<script lang="ts">
  /**
   * Panel sign-in: whether the panel requires an account. Disabling it
   * serves every visitor as the owner account, so the backend demands an
   * explicit confirmation and only the panel owner may do it.
   */
  import { api, setToken } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { currentUser, authToken as authTokenStore } from '$stores/auth';
  import { LockKeyhole } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import Switch from '$components/ui/Switch.svelte';

  let { canEditSettings }: { canEditSettings: boolean } = $props();
  let panel = $state<{ login_enabled: boolean } | null>(null);
  let accessBusy = $state(false);

  onMount(async () => {
    try { panel = await api.getPanelSettings(); } catch { /* silent */ }
  });

  async function toggleLogin(enabled: boolean) {
    // Disabling login serves EVERY visitor as the owner account, so the
    // backend demands an explicit confirmation before accepting it.
    if (!enabled && !window.confirm('Disable login? Everyone opening the panel will act as the owner account (Admin).')) return;
    accessBusy = true;
    try {
      const r = await api.updatePanelSettings(
        enabled ? { login_enabled: true } : { login_enabled: false, confirm: true },
      );
      addToast(r.message || 'Saved', 'success');
      if (panel) panel = { ...panel, login_enabled: enabled };
      if (enabled) {
        // Login is back on: the current token-less session ends at the login page.
        localStorage.removeItem('op_token');
        localStorage.removeItem('op_user');
        setToken('');
        authTokenStore.set('');
        currentUser.set(null as any);
        setTimeout(() => location.assign('/login'), 600);
      }
    } catch (e: any) {
      addToast(`Change failed: ${e.message}`, 'error');
      if (panel) panel = { ...panel, login_enabled: !enabled };
    }
    accessBusy = false;
  }
</script>

<div class="card space-y-3">
  <h2 class="card-header flex items-center gap-2"><LockKeyhole size={14} /> Panel sign-in</h2>
  <div class="flex items-start justify-between gap-4">
    <div class="min-w-0">
      <p class="text-surface-50 text-sm font-semibold">Require login</p>
      <p class="hint mt-1">
        {#if panel?.login_enabled === false}
          Login is disabled — everyone opening the panel acts as the owner account.
        {:else}
          Show the login page and require an account.
        {/if}
      </p>
      {#if $currentUser?.default_credentials}
        <p class="text-warning-300 mt-2 text-xs">
          Default credentials (Admin / 123456) are still active — change the password in Users.
        </p>
      {/if}
    </div>
    <Switch checked={panel?.login_enabled ?? true} disabled={accessBusy || !canEditSettings} name="Require login" onchange={toggleLogin} />
  </div>
  {#if !canEditSettings}
    <p class="hint">You need <code>SETTINGS_EDIT</code> to change this.</p>
  {/if}
</div>
