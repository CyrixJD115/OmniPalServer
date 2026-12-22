<script lang="ts">
  import { onMount } from 'svelte';
  import { api, setToken } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { currentUser, authToken } from '$stores/auth';
  import { loadInstances } from '$stores/instances';
  import { goto } from '$app/navigation';
  import Field from '$components/ui/Field.svelte';

  let username = $state('');
  let password = $state('');
  let loading = $state(false);
  let error = $state('');
  let loginEnabled = $state(true);

  onMount(async () => {
    try {
      const panel = await api.getPanelSettings();
      loginEnabled = panel.login_enabled;
      if (!loginEnabled) {
        // No login required; the panel serves requests as Admin.
        goto('/', { replaceState: true });
        return;
      }
    } catch { /* backend may still be starting */ }
  });

  async function handleSubmit(e: Event) {
    e.preventDefault();
    if (loading) return;
    if (!username.trim() || !password) { error = 'Enter username and password'; return; }
    loading = true;
    error = '';
    try {
      const res = await api.login(username.trim(), password);
      setToken(res.token);
      authToken.set(res.token);
      currentUser.set(res.user as any);
      localStorage.setItem('op_token', res.token);
      localStorage.setItem('op_user', JSON.stringify(res.user));
      password = '';
      await loadInstances().catch(() => {});
      addToast('Logged in', 'success');
      goto('/');
    } catch (e: any) {
      error = e.message.includes('401') ? 'Invalid username or password' : e.message.includes('429') ? 'Too many attempts. Wait before trying again.' : e.message.includes('Failed to fetch') ? 'Server unreachable' : 'Could not sign in';
    }
    loading = false;
  }
</script>

<div class="relative flex min-h-dvh items-center justify-center p-4">
  <div class="relative w-full max-w-sm">
    <!-- Brand: the OmniPal gem over the wordmark. -->
    <div class="mb-7 flex flex-col items-center text-center">
      <img src="/gem.png" alt="" width={96} height={96} class="brand-gem h-24 w-24 object-contain" />
      <h1 class="heading-gradient mt-4 text-2xl font-extrabold tracking-[0.2em] [text-indent:0.2em]">OmniPal</h1>
      <p class="text-muted mt-1.5 text-xs tracking-[0.28em] uppercase [text-indent:0.28em]">Palworld Server Control</p>
    </div>

    <div class="card space-y-4">
      <form onsubmit={handleSubmit} class="space-y-4">
        <Field label="Username">
          <input type="text" bind:value={username} autocomplete="username" class="input" />
        </Field>
        <Field label="Password">
          <input type="password" bind:value={password} autocomplete="current-password" class="input" />
        </Field>
        {#if error}
          <p class="callout callout-danger" role="alert">{error}</p>
        {/if}
        <button type="submit" disabled={loading} class="btn btn-primary w-full">
          {loading ? 'Signing in…' : 'Sign in'}
        </button>
      </form>

      <p class="hint">
        First run? Sign in with the credentials printed in the server log at first boot and change the
        password in Users.
      </p>
    </div>
  </div>
</div>
