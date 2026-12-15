<script lang="ts">
  /**
   * Panel administrators (global SETTINGS_EDIT), a section of Panel ›
   * Settings (`/panel?tab=settings&section=updates`): the panel-wide Steam
   * sign-in, and every instance's build with an Update button for those this
   * account may manage. The server enforces the same: the overview and the
   * sign-in need SETTINGS_EDIT, each update needs SERVER_MANAGE on that
   * instance.
   */
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { userPermissions } from '$stores/auth';
  import { ago } from '$lib/utils';
  import { Download, RefreshCw, Server, ShieldAlert } from '@lucide/svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import SteamSignInCard from '$lib/components/updates/SteamSignInCard.svelte';
  import UpdateDialog from '$lib/components/updates/UpdateDialog.svelte';
  import type { UpdatesOverview, UpdatesOverviewEntry } from '$types/index';

  const isAdmin = $derived($userPermissions.includes('SETTINGS_EDIT'));

  let data = $state<UpdatesOverview | null>(null);
  let error = $state('');
  let loading = $state(false);
  let dialog = $state<UpdatesOverviewEntry | null>(null);

  async function load() {
    if (!isAdmin) return;
    loading = true;
    try {
      data = await api.updatesOverview();
      error = '';
    } catch (e: any) {
      error = e.message.replace(/^API Error \d+: /, '');
    }
    loading = false;
  }
  $effect(() => {
    if (isAdmin) void load();
  });
  const timer = setInterval(() => {
    if (!document.hidden && !dialog) void load();
  }, 15000);
  onDestroy(() => clearInterval(timer));

  function closeDialog() {
    dialog = null;
    void load();
  }

  const updatable = (i: UpdatesOverviewEntry) =>
    i.can_update && (i.updating || ['running', 'stopped', 'crashed'].includes(i.status));
  const LOGIN: Record<string, string> = {
    anonymous: 'anonymous', steam_account: 'saved account', steam_signin: 'Steam sign-in', qr: 'QR code', password: 'one-time password', none: 'no login',
  };
</script>

{#if !isAdmin}
  <EmptyState icon={ShieldAlert} title="Panel administrators only">
    <p>Every instance's updates and the panel's Steam sign-in need the global <code>SETTINGS_EDIT</code> permission. Your instance's updates are on the <a href="/maintenance?tab=updates" class="text-primary-400 hover:underline">Maintenance › Game Updates</a> tab.</p>
  </EmptyState>
{:else}
  <SteamSignInCard canEdit={true} />

  <div class="card space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="card-header mb-1!">All instances</h2>
        <p class="hint">
          Latest public build: <span class="font-mono">{data?.latest.ok ? (data.latest.build_id ?? '?') : 'unknown'}</span>.
          Automatic and on-start updates log in with each instance's saved account, else the Steam sign-in above, else anonymously.
        </p>
      </div>
      <button type="button" class="btn btn-neutral btn-sm gap-2" disabled={loading} onclick={() => void load()}>
        <RefreshCw size={12} class={loading ? 'animate-spin' : ''} /> Check all
      </button>
    </div>

    {#if error}
      <p class="text-error-300 text-sm">{error}</p>
    {:else if !data}
      <div class="bg-surface-900/40 h-32 animate-pulse rounded"></div>
    {:else if data.instances.length === 0}
      <EmptyState icon={Server} title="No instances"><p>Create one on the Instances page.</p></EmptyState>
    {:else}
      <div class="overflow-x-auto">
        <table class="w-full text-sm">
          <thead>
            <tr class="text-muted border-surface-700/50 border-b text-left text-[10px] tracking-wider uppercase">
              <th class="px-3 py-2">Instance</th>
              <th class="px-3 py-2">Build</th>
              <th class="px-3 py-2">Status</th>
              <th class="px-3 py-2">Policy</th>
              <th class="px-3 py-2">Last update</th>
              <th class="px-3 py-2"></th>
            </tr>
          </thead>
          <tbody>
            {#each data.instances as i (i.id)}
              <tr class="border-surface-700/30 border-b last:border-0">
                <td class="px-3 py-2">
                  <p class="text-surface-50 font-semibold">{i.name}</p>
                  <p class="text-muted text-xs">{i.status}{i.steam_login ? ' · saved account' : ''}</p>
                </td>
                <td class="px-3 py-2 font-mono">{i.installed.build_id ?? 'not installed'}</td>
                <td class="px-3 py-2">
                  {#if i.updating}
                    <span class="chip chip-neutral">updating…</span>
                  {:else if i.update_available}
                    <span class="chip chip-warning">update available</span>
                  {:else if data.latest.ok && i.installed.build_id}
                    <span class="chip chip-success">up to date</span>
                  {:else}
                    <span class="text-muted text-xs">unknown</span>
                  {/if}
                </td>
                <td class="text-muted px-3 py-2 text-xs">
                  {[i.policy.on_start ? 'before start' : '', i.policy.auto ? `auto / ${i.policy.check_minutes} min` : ''].filter(Boolean).join(' · ') || 'manual only'}
                </td>
                <td class="max-w-72 px-3 py-2 text-xs">
                  {#if i.last_update}
                    {@const r = i.last_update}
                    <p class={r.ok ? 'text-success-300' : 'text-error-300'}>
                      {r.ok ? (r.from_build === r.to_build ? `verified ${r.to_build ?? ''}` : `${r.from_build ?? 'none'} → ${r.to_build ?? '?'}`) : (r.error ?? 'failed')}
                    </p>
                    <p class="text-muted">{ago(r.at)} · {LOGIN[r.login] ?? r.login}</p>
                  {:else}
                    <span class="text-muted">never</span>
                  {/if}
                </td>
                <td class="px-3 py-2 text-right">
                  {#if i.can_update}
                    <button type="button" class="btn btn-sm {i.update_available ? 'btn-primary' : 'btn-neutral'} gap-2"
                            disabled={!updatable(i)} onclick={() => (dialog = i)}>
                      <Download size={12} /> {i.updating ? 'Follow' : 'Update'}
                    </button>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
{/if}

{#if dialog}
  <UpdateDialog instanceId={dialog.id} instanceName={dialog.name} onclose={closeDialog} />
{/if}
