<script lang="ts">
  /**
   * One instance in the instances grid: identity/status header, memory and
   * CPU usage bars, disk monitoring, shared-with line, and the lifecycle
   * action row. Capability flags are computed by the page; every action is
   * delegated back through callback props.
   */
  import {
    RotateCw, Square, Play, Terminal, Settings2, Trash2, Download,
    Cpu, MemoryStick, ShieldAlert, ShieldCheck, Users2, HardDrive, Globe
  } from '@lucide/svelte';
  import type { Instance, RoleInfo } from '$types/index';
  import { statusBadge, fmtMb, fmtUptime, memBar } from '$lib/instances/format';
  import { roleInfo } from '$lib/instances/access';
  import { communityExposureWarning } from '$lib/instances/community';

  let {
    instance, active, acting, canAct, canEdit, canDelete, roleCatalog,
    onact, onopen, onedit, ondelete, onupdate,
  }: {
    instance: Instance;
    active: boolean;
    acting: string | null;
    canAct: boolean;
    canEdit: boolean;
    canDelete: boolean;
    roleCatalog: RoleInfo[];
    onact: (action: string) => void;
    onopen: () => void;
    onedit: () => void;
    ondelete: () => void;
    /** Open the game-update dialog for this instance. */
    onupdate?: () => void;
  } = $props();

  /** An update stops the server, so its state must be settled first (or one
   *  is already running, to follow). */
  const updatable = $derived(['running', 'stopped', 'crashed', 'updating'].includes(instance.status));

  const listed = $derived(instance.palworld?.flags?.community ?? false);
  /** Set when the server is listed but bound to an address the internet cannot reach. */
  const exposure = $derived(communityExposureWarning(listed, instance.docker?.bind_ip ?? ''));
  /** REST/RCON published outside the container, as "REST API on 127.0.0.1:18212". */
  const exposedAdmin = $derived(
    (['rest', 'rcon'] as const)
      .map((k) => ({ k, n: instance.network?.[k] }))
      .filter(({ n }) => n && n.expose !== 'internal')
      .map(({ k, n }) => `${k === 'rest' ? 'REST API' : 'RCON'} on ${n!.address === '0.0.0.0' ? 'every interface' : n!.address}:${n!.host_port}`),
  );
</script>

<div class="card flex flex-col gap-3">
  <div class="flex items-start justify-between gap-3">
    <div class="min-w-0">
      <div class="flex items-center gap-2">
        <span class="status-dot {instance.status}"></span>
        <h3 class="text-sm font-bold text-surface-50 truncate">{instance.name}</h3>
        {#if active}
          <span class="px-1.5 py-0.5 border border-primary-500/40 bg-primary-500/10 text-primary-300 text-[10px] uppercase tracking-wider">active</span>
        {/if}
        {#if exposedAdmin.length > 0}
          <span class="px-1.5 py-0.5 border border-error-500/40 bg-error-500/10 text-error-300 text-[10px] uppercase tracking-wider flex items-center gap-1 shrink-0"
                title={`Exposed outside the container: ${exposedAdmin.join('; ')}. Edit → Network exposure to change it.`}>
            <ShieldAlert size={9} /> admin port exposed
          </span>
        {/if}
        {#if listed}
          <span class="px-1.5 py-0.5 border border-success-500/40 bg-success-500/10 text-success-300 text-[10px] uppercase tracking-wider flex items-center gap-1 shrink-0"
                title="Registered on Palworld's in-game community server list">
            <Globe size={9} /> community
          </span>
        {/if}
      </div>
      <p class="text-[10px] uppercase tracking-wider text-muted mt-1">
        {instance.owner} · port {instance.port}{#if instance.query_port} / {instance.query_port}{/if} · up {fmtUptime(instance.uptime)}
      </p>
    </div>
    <div class="flex flex-col items-end gap-1 shrink-0">
      <span class="px-1.5 py-0.5 border text-[10px] uppercase tracking-wider {statusBadge(instance.status)}" title="Limits enforced by the container runtime">
        docker
      </span>
    </div>
  </div>

  <div class="grid grid-cols-2 gap-3 text-xs">
    <div>
      <div class="flex justify-between text-muted mb-1">
        <span class="uppercase tracking-wider text-[10px] flex items-center gap-1"><MemoryStick size={10} /> Memory</span>
        <span class="font-mono">
          {#if instance.usage}{fmtMb(instance.usage.memory_mb)}{/if}
          {#if instance.resources.memory_mb}/ {fmtMb(instance.resources.memory_mb)}{:else}(no limit){/if}
        </span>
      </div>
      <div class="h-1.5 bg-surface-700">
        <div class="h-full bg-primary-500" style="width: {memBar(instance)}%"></div>
      </div>
    </div>
    <div>
      <div class="flex justify-between text-muted mb-1">
        <span class="uppercase tracking-wider text-[10px] flex items-center gap-1"><Cpu size={10} /> CPU</span>
        <span class="font-mono">
          {#if instance.usage}{instance.usage.cpu_percent.toFixed(1)}%{/if}
          {#if instance.resources.cpus}/ {instance.resources.cpus} CPU{:else}(no limit){/if}
        </span>
      </div>
      <div class="h-1.5 bg-surface-700">
        <div class="h-full bg-success-500" style="width: {instance.resources.cpus && instance.usage ? Math.min(100, (instance.usage.cpu_percent / (instance.resources.cpus * 100)) * 100) : Math.min(100, instance.usage?.cpu_percent ?? 0)}%"></div>
      </div>
    </div>
  </div>

  <div class="flex justify-between text-muted text-[10px] uppercase tracking-wider">
    <span class="flex items-center gap-1"><HardDrive size={10} /> Disk (monitored, unenforced)</span>
    <span class="font-mono text-surface-300">{instance.usage ? fmtMb(instance.usage.disk_mb ?? 0) : '…'}</span>
  </div>
  {#if instance.access.length > 0}
    <p class="text-[10px] text-muted flex items-center gap-1">
      <Users2 size={10} />
      Shared with
      {#each instance.access as a, ai}{#if ai > 0},{/if}
        {a.user} ({a.roles.map((r) => roleInfo(roleCatalog, r)?.display_name ?? r).join('/')}){/each}
    </p>
  {/if}

  {#if exposure}
    <p class="text-[10px] text-warning-300 flex items-start gap-1" title="Edit the instance: clear the bind IP, or use the public address">
      <ShieldAlert size={10} class="shrink-0 mt-0.5" />
      <span>{exposure}</span>
    </p>
  {/if}

  <div class="flex flex-wrap gap-2 pt-1 border-t border-surface-700/40">
    {#if canAct}
      {#if instance.status === 'running'}
        <button onclick={() => onact('restart')} disabled={acting !== null}
                class="btn btn-neutral flex items-center gap-1.5 btn-sm">
          <RotateCw size={12} /> {acting === `${instance.id}:restart` ? 'Restarting…' : 'Restart'}
        </button>
        <button onclick={() => onact('stop')} disabled={acting !== null}
                class="btn btn-danger flex items-center gap-1.5 btn-sm">
          <Square size={12} /> Stop
        </button>
      {:else if instance.status === 'restarting' || instance.status === 'updating'}
        <!-- A restart or game update is on its way; Stop stays available so it can be cut. -->
        <button onclick={() => onact('stop')} disabled={acting !== null}
                class="btn btn-danger flex items-center gap-1.5 btn-sm">
          <Square size={12} /> Stop
        </button>
      {:else if instance.status !== 'starting' && instance.status !== 'stopping'}
        <button onclick={() => onact('start')} disabled={acting !== null}
                class="btn btn-success flex items-center gap-1.5 btn-sm">
          <Play size={12} /> {acting === `${instance.id}:start` ? 'Starting…' : 'Start'}
        </button>
      {/if}
    {/if}
    {#if canAct && onupdate && updatable}
      <button onclick={onupdate} disabled={acting !== null} class="btn btn-neutral flex items-center gap-1.5 btn-sm"
              title="Download the latest game build (stops the server meanwhile)">
        <Download size={12} class={instance.status === 'updating' ? 'animate-pulse' : ''} />
        {instance.status === 'updating' ? 'Updating…' : 'Update'}
      </button>
    {/if}
    <button onclick={onopen} class="btn btn-neutral flex items-center gap-1.5 btn-sm">
      <Terminal size={12} /> Console
    </button>
    {#if canEdit}
      <button onclick={onedit} class="btn btn-neutral flex items-center gap-1.5 btn-sm">
        <Settings2 size={12} /> Edit
      </button>
    {/if}
    {#if canDelete}
      <button onclick={ondelete} class="btn btn-danger flex items-center gap-1.5 ml-auto btn-sm">
        <Trash2 size={12} /> Delete
      </button>
    {/if}
  </div>
</div>
