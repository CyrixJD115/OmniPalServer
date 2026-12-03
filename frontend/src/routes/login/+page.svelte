<script lang="ts">
  import { onMount } from 'svelte';
  import { api, setToken } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { currentUser, authToken } from '$stores/auth';
  import { goto } from '$app/navigation';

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
    if (!username.trim() || !password.trim()) { error = 'Enter username and password'; return; }
    loading = true;
    error = '';
    try {
      const res = await api.login(username.trim(), password.trim());
      setToken(res.token);
      authToken.set(res.token);
      currentUser.set(res.user as any);
      localStorage.setItem('op_token', res.token);
      localStorage.setItem('op_user', JSON.stringify(res.user));
      addToast('Logged in', 'success');
      goto('/');
    } catch (e: any) {
      error = e.message.includes('401') ? 'Invalid username or password' : 'Server unreachable';
    }
    loading = false;
  }
</script>

<div class="min-h-screen bg-deep-950 flex items-center justify-center p-4 relative overflow-hidden"
     style="background-image:
       radial-gradient(ellipse at 50% 12%, rgb(var(--pal-500) / 0.10) 0%, transparent 55%),
       radial-gradient(ellipse at 50% 115%, rgb(var(--deep-500) / 0.30) 0%, transparent 60%);">
  <div class="w-full max-w-sm relative">
    <!-- Brand: the Omnipal gem over the wordmark. -->
    <div class="flex flex-col items-center mb-7 text-center">
      <img src="/gem.png" alt="" width={96} height={96}
           class="brand-gem w-24 h-24 object-contain" />
      <h1 class="pal-heading text-strong font-bold text-xl uppercase tracking-[0.35em] mt-4 [text-indent:0.35em]">OmniPal</h1>
      <p class="text-deep-400 text-[11px] uppercase tracking-[0.28em] mt-1.5 [text-indent:0.28em]">Palworld Server Control</p>
    </div>

    <div class="card p-8">
      <p class="text-deep-300 text-xs uppercase tracking-wider mb-4">Sign In</p>

      <form onsubmit={handleSubmit} class="space-y-3">
        <input type="text" bind:value={username} placeholder="Username"
               class="input w-full text-sm" autocomplete="username" />
        <input type="password" bind:value={password} placeholder="Password"
               class="input w-full text-sm" autocomplete="current-password" />
        {#if error}
          <p class="text-red-400 text-xs uppercase tracking-wider" role="alert">{error}</p>
        {/if}
        <button type="submit" disabled={loading} class="btn-primary w-full text-xs">
          {loading ? 'Signing in...' : 'Sign In'}
        </button>
      </form>

      <div class="mt-5 pt-4 border-t border-deep-600/30">
        <p class="text-[10px] text-deep-400 uppercase tracking-wider leading-relaxed">
          First run? Sign in with the credentials printed in the server log at
          first boot (default Admin / 123456) and change the password in Users.
        </p>
      </div>
    </div>
  </div>
</div>
