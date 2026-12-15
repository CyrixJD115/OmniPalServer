<script lang="ts">
  /**
   * Create-instance modal: name, ports, Palworld toggles, Docker options and
   * resource limits, bound to the page's create model. Submission and
   * dismissal are delegated to the page.
   */
  import { ShieldAlert, Globe } from '@lucide/svelte';
  import type { HostInfo } from '$types/index';
  import type { CreateInstanceForm } from '$lib/instances/forms';
  import { communityExposureWarning } from '$lib/instances/community';
  import NetworkExposureFields from './NetworkExposureFields.svelte';

  let { form = $bindable(), hostInfo, creating, canSetResources = false, oncreate, onclose }: {
    form: CreateInstanceForm;
    hostInfo: HostInfo | null;
    creating: boolean;
    /** Panel owner or global INSTANCES_LIMITS: may pick CPU/memory/Docker. */
    canSetResources?: boolean;
    oncreate: () => void;
    onclose: () => void;
  } = $props();

  /** Set when listing is on but the ports are bound to a private address. */
  const exposure = $derived(communityExposureWarning(form.community, form.bindIp));
</script>

<div class="modal-overlay" role="dialog" aria-modal="true" tabindex="-1"
     onclick={(e) => { if (e.target === e.currentTarget) onclose(); }}
     onkeydown={(e) => { if (e.key === 'Escape') onclose(); }}>
  <div class="card modal-panel max-w-md">
    <h2 class="text-sm font-bold text-surface-50 uppercase tracking-wider mb-4">New Palworld Server</h2>
    <div class="space-y-3">
      <div>
        <label for="ci-name" class="text-[10px] uppercase tracking-wider text-muted">Name</label>
        <input id="ci-name" bind:value={form.name} placeholder="My Palworld Server" class="input w-full text-xs mt-1" />
      </div>
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <div>
          <label for="ci-game-port" class="text-[10px] uppercase tracking-wider text-muted">Game port (blank = auto)</label>
          <input id="ci-game-port" bind:value={form.gamePort} type="number" placeholder="8211" class="input w-full text-xs mt-1" />
        </div>
        <div>
          <label for="ci-query-port" class="text-[10px] uppercase tracking-wider text-muted">Query port (blank = auto)</label>
          <input id="ci-query-port" bind:value={form.queryPort} type="number" placeholder="27015" class="input w-full text-xs mt-1" />
        </div>
      </div>
      <div class="space-y-1.5 text-xs text-surface-300">
        <label class="flex items-center gap-2 cursor-pointer" title="-useperfthreads -NoAsyncLoadingThread -UseMultithreadForDS -NumberOfWorkerThreadsServer=N">
          <input type="checkbox" bind:checked={form.multithreading} class="accent-primary-500" /> Multithreading launch flags
        </label>
        <label class="flex items-center gap-2 cursor-pointer" title="-publiclobby: register as a community server (needed for console crossplay joins)">
          <input type="checkbox" bind:checked={form.community} class="accent-primary-500" /> Community server listing
        </label>
        <label class="flex items-center gap-2 cursor-pointer" title="UE4SS Lua/C++ script mods via the Windows binary under GE-Proton">
          <input type="checkbox" bind:checked={form.enableUe4ss} class="accent-primary-500" /> Enable UE4SS
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={form.autostart} class="accent-primary-500" /> Start when the panel starts
        </label>
      </div>
      {#if form.community}
        <div class="p-2 border text-[11px] leading-relaxed {exposure ? 'border-warning-600/50 bg-warning-900/20 text-warning-200' : 'border-surface-600/40 bg-surface-900/40 text-surface-300'}">
          <p class="flex items-start gap-2">
            <Globe size={12} class="shrink-0 mt-0.5 {exposure ? 'text-warning-300' : 'text-primary-300'}" />
            <span>Registers the server on Palworld's in-game community list. The game and query ports must be reachable from the internet (forward both, UDP).</span>
          </p>
          {#if exposure}
            <p class="mt-1">{exposure} Leave <strong>Bind IP</strong> empty to publish on every interface.</p>
          {/if}
        </div>
      {/if}
      {#if canSetResources}
        <div>
          <label for="ci-image" class="text-[10px] uppercase tracking-wider text-muted">Image (blank = panel default)</label>
          <input id="ci-image" bind:value={form.image} placeholder="omnipal-palworld:psp-…" class="input w-full text-xs mt-1" />
          <label for="ci-bind-ip" class="block mt-3"><span class="text-[10px] uppercase tracking-wider text-muted">Bind IP (blank = all interfaces)</span>
            <input id="ci-bind-ip" bind:value={form.bindIp} placeholder="100.64.0.5 / 127.0.0.1" class="input w-full text-xs mt-1" />
            <span class="block text-[10px] text-surface-500 mt-1">Where Public ports are published (e.g. your tailscale IP). Blank = every interface, which Docker opens past host firewalls.</span>
          </label>
        </div>
        <NetworkExposureFields idPrefix="ci"
          bind:gameExpose={form.gameExpose} bind:queryExpose={form.queryExpose}
          bind:restExpose={form.restExpose} bind:restHostPort={form.restHostPort}
          bind:rconExpose={form.rconExpose} bind:rconHostPort={form.rconHostPort}
          bind:acknowledgeRisk={form.acknowledgeRisk}
          bindIp={form.bindIp} gamePort={form.gamePort} queryPort={form.queryPort}
          before={{ rest: 'internal', rcon: 'internal', bindIp: '' }} />
        <div>
          <label for="ci-mounts" class="text-[10px] uppercase tracking-wider text-muted">Extra bind mounts (one host:container[:opts] per line)</label>
          <textarea id="ci-mounts" bind:value={form.mounts} rows="2" placeholder="/mnt/pal/shared:/palworld/shared:ro" class="input w-full text-xs mt-1 font-mono"></textarea>
        </div>
        <div>
          <label for="ci-ports" class="text-[10px] uppercase tracking-wider text-muted">Extra published ports (one host[:container][/tcp|udp] per line)</label>
          <textarea id="ci-ports" bind:value={form.ports} rows="2" placeholder={'17992/tcp\n17993/tcp\n17994:17993/tcp'} class="input w-full text-xs mt-1 font-mono"></textarea>
          <span class="block text-[10px] text-surface-500 mt-1">Published on the bind IP. Use Network exposure above for the REST API and RCON. <code>host:container</code> maps a host port onto a port inside the container (e.g. <code>17994:17993</code> for PalDefender); the mod's RESTConfig.json must name the <em>container</em> side.</span>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label for="ci-memory" class="text-[10px] uppercase tracking-wider text-muted">Memory limit (MB, blank = ∞)</label>
            <input id="ci-memory" bind:value={form.memory} type="number" placeholder="16384" class="input w-full text-xs mt-1" />
          </div>
          <div>
            <label for="ci-cpus" class="text-[10px] uppercase tracking-wider text-muted">CPU limit (blank = ∞)</label>
            <input id="ci-cpus" bind:value={form.cpus} type="number" step="0.5" placeholder="4" class="input w-full text-xs mt-1" />
          </div>
        </div>
      {:else}
        <p class="text-[11px] text-surface-300 p-2 border border-surface-600/40 bg-surface-900/40 flex items-start gap-2">
          <ShieldAlert size={12} class="shrink-0 mt-0.5 text-primary-300" />
          <span>CPU, memory and Docker settings are set by the panel owner. If your account has quotas, the new server gets its share of them automatically.</span>
        </p>
      {/if}
      <div>
        <p class="text-[10px] text-muted mt-1">
          {#if hostInfo?.capabilities?.docker}
            Docker daemon {hostInfo.capabilities.docker} reachable — the game image is built from the vendored
            psp-palworld-server tree on first start (SteamCMD + GE-Proton download, several minutes).
          {:else}
            <span class="text-warning-400 flex items-start gap-1">
              <ShieldAlert size={10} class="shrink-0 mt-0.5" />
              Docker daemon not reachable — the instance can be created but not started.
            </span>
          {/if}
        </p>
      </div>
    </div>
    <div class="modal-footer">
      <button onclick={onclose} class="btn btn-ghost btn-sm">Cancel</button>
      <button onclick={oncreate} disabled={creating || !form.name.trim()}
              class="btn btn-primary disabled:opacity-40 btn-sm">
        {creating ? 'Creating…' : 'Create'}
      </button>
    </div>
  </div>
</div>
