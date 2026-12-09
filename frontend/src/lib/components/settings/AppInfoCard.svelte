<script lang="ts">
  /**
   * About: the panel's own configuration, as the API reports it. Holders of
   * SETTINGS_VIEW get the full file (paths, bind address, image); everyone
   * else sees the part that is not sensitive. `secret_key` never leaves the
   * server either way.
   */
  import { api } from '$lib/api/client';
  import { userPermissions } from '$stores/auth';
  import { onMount } from 'svelte';
  import { Info } from '@lucide/svelte';

  const LABELS: Record<string, string> = {
    app_name: 'Panel name', debug: 'Debug logging', host: 'Bind address', port: 'Port', api_prefix: 'API prefix',
    cors_origins: 'Allowed origins', data_dir: 'Data directory', logs_dir: 'Log directory', cache_dir: 'Cache directory',
    docker_image: 'Game server image', psp_dir: 'psp-palworld-server tree', docker_allow_host_mounts: 'Host bind mounts',
    backup_hooks_enabled: 'Backup command hooks', host_reserve_mb: 'Host memory reserve', ws_heartbeat_interval: 'Status stream heartbeat',
    console_max_lines: 'Console history', console_max_bytes: 'Console journal (memory)', console_max_line_bytes: 'Longest console line',
    console_journal_bytes: 'Console journal on disk',
  };
  const UNITS: Record<string, string> = {
    host_reserve_mb: ' MB', ws_heartbeat_interval: ' s', console_max_lines: ' lines', console_max_bytes: ' B', console_max_line_bytes: ' B', console_journal_bytes: ' B',
  };

  let s = $state<Record<string, unknown>>({});
  let error = $state('');
  const full = $derived($userPermissions.includes('SETTINGS_VIEW'));

  function bytes(n: number): string {
    if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(1)} GB`;
    if (n >= 1024 ** 2) return `${Math.round(n / 1024 ** 2)} MB`;
    if (n >= 1024) return `${Math.round(n / 1024)} KB`;
    return `${n} B`;
  }
  /** Text for a value; numbers carrying a byte unit are scaled. */
  function show(k: string, v: unknown): string {
    if (typeof v === 'boolean') return v ? 'on' : 'off';
    if (Array.isArray(v)) return v.length ? v.join(', ') : '—';
    if (typeof v === 'number' || typeof v === 'string') {
      const n = Number(v);
      const unit = UNITS[k] ?? '';
      if (unit === ' B' && Number.isFinite(n)) return bytes(n);
      return `${v}${unit}`;
    }
    return String(v ?? '—');
  }

  onMount(async () => {
    try { s = await api.getSettings(); } catch (e: any) { error = e.message; }
  });
</script>

<div class="card">
  <h2 class="card-header flex items-center gap-2"><Info size={14} /> Panel</h2>
  {#if error}
    <p class="text-error-300 text-sm">{error}</p>
  {:else}
    <dl class="grid grid-cols-1 gap-x-8 gap-y-3 sm:grid-cols-2">
      {#each Object.entries(s).filter(([k]) => k !== 'ok') as [k, v] (k)}
        <div class="flex items-baseline justify-between gap-4 border-b border-surface-700/40 pb-2">
          <dt class="text-muted text-xs" title={k}>{LABELS[k] ?? k}</dt>
          <dd class="text-surface-50 truncate text-sm" title={show(k, v)}>{show(k, v)}</dd>
        </div>
      {/each}
    </dl>
    {#if !full}
      <p class="hint mt-4">Paths, the bind address and the image are shown to accounts holding <code>SETTINGS_VIEW</code>.</p>
    {/if}
  {/if}
</div>
