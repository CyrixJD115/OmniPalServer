<script lang="ts">
  /**
   * Game Updates: every instance's installed vs latest build with an Update
   * button each, the panel-wide Steam sign-in (QR code or password; only
   * Steam's token is kept), and the active instance's update policy and last
   * report.
   */
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { instances, activeInstance } from '$stores/instances';
  import { userPermissions } from '$stores/auth';
  import { ago } from '$lib/utils';
  import { Download, RefreshCw, Server } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';
  import SteamSignInCard from '$lib/components/updates/SteamSignInCard.svelte';
  import UpdateDialog from '$lib/components/updates/UpdateDialog.svelte';
  import GameUpdatesCard from '$lib/components/settings/GameUpdatesCard.svelte';
  import type { Instance, ServerVersion } from '$types/index';

  const visible = $derived($instances.filter((i) => i.permissions?.includes('SERVER_VIEW')));
  const canSignIn = $derived($userPermissions.includes('SETTINGS_VIEW'));
  const canEditSignIn = $derived($userPermissions.includes('SETTINGS_EDIT'));
  const canEditActive = $derived(!!$activeInstance?.permissions?.includes('SERVER_MANAGE'));

  let versions = $state<Record<string, ServerVersion | { error: string }>>({});
  let loading = $state(false);
  let dialog = $state<Instance | null>(null);

  async function load() {
    loading = true;
    const list = visible;
    const results = await Promise.all(
      list.map(async (i) => {
        try {
          return [i.id, await api.serverVersion(i.id)] as const;
        } catch (e: any) {
          return [i.id, { error: e.message.replace(/^API Error \d+: /, '') }] as const;
        }
      }),
    );
    versions = Object.fromEntries(results);
    loading = false;
  }

  let loadedFor = '';
  $effect(() => {
    const key = visible.map((i) => i.id).join(',');
    if (key !== loadedFor) {
      loadedFor = key;
      void load();
    }
  });
  const timer = setInterval(() => {
    if (!document.hidden && !dialog) void load();
  }, 20000);
  onDestroy(() => clearInterval(timer));

  function closeDialog() {
    dialog = null;
    void load();
  }

  const updatable = (i: Instance) =>
    i.permissions?.includes('SERVER_MANAGE') && ['running', 'stopped', 'crashed'].includes(i.status);
  const LOGIN: Record<string, string> = {
    anonymous: 'anonymous', steam_account: 'saved account', steam_signin: 'Steam sign-in', qr: 'QR code', password: 'one-time password', none: 'no login',
  };
</script>

<div class="page">
  <PageHeader title="Game Updates" subtitle="Download new Palworld builds. Restarting never updates; these do.">
    {#snippet actions()}
      <button type="button" class="btn btn-neutral btn-sm gap-2" disabled={loading} onclick={() => void load()}>
        <RefreshCw size={12} class={loading ? 'animate-spin' : ''} /> Check all
      </button>
    {/snippet}
  </PageHeader>

  {#if canSignIn}
    <SteamSignInCard canEdit={canEditSignIn} />
  {/if}

  {#if visible.length === 0}
    <EmptyState icon={Server} title="No instances">
      <p>Create an instance on the Instances page first.</p>
    </EmptyState>
  {:else}
    <div class="card overflow-x-auto p-0!">
      <table class="w-full text-sm">
        <thead>
          <tr class="text-muted border-surface-700/50 border-b text-left text-[10px] tracking-wider uppercase">
            <th class="px-4 py-2">Instance</th>
            <th class="px-4 py-2">Status</th>
            <th class="px-4 py-2">Installed</th>
            <th class="px-4 py-2">Latest</th>
            <th class="px-4 py-2">Last update</th>
            <th class="px-4 py-2"></th>
          </tr>
        </thead>
        <tbody>
          {#each visible as i (i.id)}
            {@const v = versions[i.id]}
            {@const info = v && !('error' in v) ? v : null}
            <tr class="border-surface-700/30 border-b last:border-0">
              <td class="px-4 py-2">
                <p class="text-surface-50 font-semibold">{i.name}</p>
                {#if info?.game_version}<p class="text-muted font-mono text-xs">{info.game_version}</p>{/if}
              </td>
              <td class="px-4 py-2">
                {#if i.status === 'updating' || info?.updating}
                  <span class="chip chip-neutral">updating…</span>
                {:else if info?.update_available}
                  <span class="chip chip-warning">update available</span>
                {:else if info?.latest.ok && info.installed.build_id}
                  <span class="chip chip-success">up to date</span>
                {:else}
                  <span class="text-muted text-xs">{i.status}</span>
                {/if}
              </td>
              <td class="px-4 py-2 font-mono">{info ? (info.installed.build_id ?? 'not installed') : '…'}</td>
              <td class="px-4 py-2 font-mono">{info ? (info.latest.ok ? (info.latest.build_id ?? '?') : 'unknown') : '…'}</td>
              <td class="max-w-72 px-4 py-2 text-xs">
                {#if v && 'error' in v}
                  <span class="text-error-300">{v.error}</span>
                {:else if info?.last_update}
                  {@const r = info.last_update}
                  <p class={r.ok ? 'text-success-300' : 'text-error-300'}>
                    {r.ok ? (r.from_build === r.to_build ? `verified ${r.to_build ?? ''}` : `${r.from_build ?? 'none'} → ${r.to_build ?? '?'}`) : (r.error ?? 'failed')}
                  </p>
                  <p class="text-muted">{ago(r.at)} · {LOGIN[r.login] ?? r.login}</p>
                {:else}
                  <span class="text-muted">never</span>
                {/if}
              </td>
              <td class="px-4 py-2 text-right">
                {#if i.permissions?.includes('SERVER_MANAGE')}
                  <button type="button" class="btn btn-sm {info?.update_available ? 'btn-primary' : 'btn-neutral'} gap-2"
                          disabled={!updatable(i) && !(i.status === 'updating' || info?.updating)} onclick={() => (dialog = i)}>
                    <Download size={12} /> {i.status === 'updating' || info?.updating ? 'Follow' : 'Update'}
                  </button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#if $activeInstance}
    <GameUpdatesCard canEdit={canEditActive} />
  {/if}
</div>

{#if dialog}
  <UpdateDialog instanceId={dialog.id} instanceName={dialog.name} onclose={closeDialog} />
{/if}
