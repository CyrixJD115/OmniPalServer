<script lang="ts">
  /**
   * Network exposure for one instance: who can reach the game port, the
   * query port, the REST API and RCON. REST/RCON default to "Inside Docker
   * only" (the panel reaches them through docker exec); exposing either
   * shows the security warning and needs the acknowledgement checkbox,
   * which the API checks again. Public ports get the port-forward note.
   */
  import { ShieldAlert, Network } from '@lucide/svelte';
  import type { Exposure } from '$types/index';
  import { EXPOSURE_CHOICES, duplicatePorts, hostPortOf, portForwardNote, securityWarning, widenedServices } from '$lib/instances/exposure';

  let {
    gameExpose = $bindable(),
    queryExpose = $bindable(),
    restExpose = $bindable(),
    restHostPort = $bindable(),
    rconExpose = $bindable(),
    rconHostPort = $bindable(),
    acknowledgeRisk = $bindable(),
    bindIp,
    gamePort,
    queryPort,
    restContainerPort = 8212,
    rconContainerPort = 25575,
    rconEnabled = null,
    before,
    idPrefix,
  }: {
    gameExpose: Exposure;
    queryExpose: Exposure;
    restExpose: Exposure;
    restHostPort: string | number;
    rconExpose: Exposure;
    rconHostPort: string | number;
    acknowledgeRisk: boolean;
    bindIp: string;
    gamePort: string | number;
    queryPort: string | number;
    restContainerPort?: number;
    rconContainerPort?: number;
    /** RCONEnabled in the ini; null when unknown (a new instance). */
    rconEnabled?: boolean | null;
    /** The saved exposure, to tell a widening apart from an unchanged one. */
    before: { rest: Exposure; rcon: Exposure; bindIp: string };
    idPrefix: string;
  } = $props();

  const widened = $derived(widenedServices(before, { rest: restExpose, rcon: rconExpose, bindIp }));
  const exposedServices = $derived(
    [restExpose !== 'internal' ? 'REST API' : null, rconExpose !== 'internal' ? 'RCON' : null].filter(Boolean) as string[],
  );
  const where = $derived(bindIp.trim() || 'every interface');
  const restPort = $derived(hostPortOf(restHostPort) || restContainerPort);
  const rconPort = $derived(hostPortOf(rconHostPort) || rconContainerPort);
  const publicPorts = $derived(
    [
      gameExpose === 'public' ? `game ${Number(gamePort) || 'auto'}/udp` : null,
      queryExpose === 'public' ? `query ${Number(queryPort) || 'auto'}/udp` : null,
      restExpose === 'public' ? `REST API ${restPort}/tcp` : null,
      rconExpose === 'public' ? `RCON ${rconPort}/tcp` : null,
    ].filter(Boolean) as string[],
  );
  const duplicate = $derived(
    duplicatePorts([
      { label: 'game', port: Number(gamePort) || 0, proto: 'udp', published: gameExpose !== 'internal' },
      { label: 'query', port: Number(queryPort) || 0, proto: 'udp', published: queryExpose !== 'internal' },
      { label: 'REST API', port: restPort, proto: 'tcp', published: restExpose !== 'internal' },
      { label: 'RCON', port: rconPort, proto: 'tcp', published: rconExpose !== 'internal' },
    ]),
  );

  function hint(value: Exposure): string {
    return EXPOSURE_CHOICES.find((c) => c.value === value)?.hint ?? '';
  }
</script>

<div class="space-y-2">
  <p class="text-[10px] uppercase tracking-wider text-muted flex items-center gap-1.5"><Network size={11} /> Network exposure</p>
  <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
    <label class="block">
      <span class="text-[10px] uppercase tracking-wider text-muted">Game port (UDP)</span>
      <select bind:value={gameExpose} class="input w-full text-xs mt-1" title={hint(gameExpose)}>
        {#each EXPOSURE_CHOICES as c (c.value)}<option value={c.value}>{c.label}</option>{/each}
      </select>
    </label>
    <label class="block">
      <span class="text-[10px] uppercase tracking-wider text-muted">Query port (UDP)</span>
      <select bind:value={queryExpose} class="input w-full text-xs mt-1" title={hint(queryExpose)}>
        {#each EXPOSURE_CHOICES as c (c.value)}<option value={c.value}>{c.label}</option>{/each}
      </select>
    </label>
    <div>
      <label for="{idPrefix}-rest-expose" class="text-[10px] uppercase tracking-wider text-muted">REST API (TCP, container {restContainerPort})</label>
      <div class="flex gap-2 mt-1">
        <select id="{idPrefix}-rest-expose" bind:value={restExpose} class="input flex-1 min-w-0 text-xs" title={hint(restExpose)}>
          {#each EXPOSURE_CHOICES as c (c.value)}<option value={c.value}>{c.label}</option>{/each}
        </select>
        {#if restExpose !== 'internal'}
          <input bind:value={restHostPort} type="number" min="1" max="65535" placeholder={String(restContainerPort)}
                 class="input w-24 text-xs" aria-label="REST API host port" title="Host port (blank = {restContainerPort})" />
        {/if}
      </div>
    </div>
    <div>
      <label for="{idPrefix}-rcon-expose" class="text-[10px] uppercase tracking-wider text-muted">RCON (TCP, container {rconContainerPort})</label>
      <div class="flex gap-2 mt-1">
        <select id="{idPrefix}-rcon-expose" bind:value={rconExpose} class="input flex-1 min-w-0 text-xs" title={hint(rconExpose)}>
          {#each EXPOSURE_CHOICES as c (c.value)}<option value={c.value}>{c.label}</option>{/each}
        </select>
        {#if rconExpose !== 'internal'}
          <input bind:value={rconHostPort} type="number" min="1" max="65535" placeholder={String(rconContainerPort)}
                 class="input w-24 text-xs" aria-label="RCON host port" title="Host port (blank = {rconContainerPort})" />
        {/if}
      </div>
    </div>
  </div>
  <p class="text-[10px] text-surface-500 leading-relaxed">
    <strong>Inside Docker only</strong>: not published (the panel still uses it). <strong>This machine only</strong>: 127.0.0.1.
    <strong>Public</strong>: {where}. Ports are checked against everything else on the host before they are saved and again at every start.
  </p>
  {#if gameExpose === 'internal'}
    <p class="text-[10px] text-warning-400">With the game port inside Docker only, no player can join.</p>
  {/if}
  {#if duplicate}
    <p class="text-[10px] text-error-300">{duplicate}</p>
  {/if}
  {#if rconExpose !== 'internal' && rconEnabled === false}
    <p class="text-[10px] text-warning-400">RCONEnabled is off in World Settings, so nothing answers on the RCON port until you turn it on.</p>
  {/if}

  {#if exposedServices.length > 0}
    <div class="p-2 border border-error-600/50 bg-error-900/20 text-[11px] leading-relaxed text-error-200 space-y-1.5">
      <p class="flex items-start gap-2">
        <ShieldAlert size={12} class="shrink-0 mt-0.5 text-error-300" />
        <span><strong>Security warning.</strong> {securityWarning(exposedServices)}</span>
      </p>
      {#if widened.length > 0}
        <label class="flex items-start gap-2 cursor-pointer text-error-100">
          <input type="checkbox" bind:checked={acknowledgeRisk} class="accent-error-500 mt-0.5" />
          <span>I understand the risk and want to expose the {widened.join(' and ')} outside the container.</span>
        </label>
      {/if}
    </div>
  {/if}

  {#if publicPorts.length > 0}
    <div class="p-2 border border-surface-600/40 bg-surface-900/40 text-[11px] leading-relaxed text-surface-300">
      {portForwardNote(publicPorts.join(', '))}
    </div>
  {/if}
</div>
