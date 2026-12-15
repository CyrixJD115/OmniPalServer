<script lang="ts">
  /**
   * Edit-instance modal: identity, ports, Palworld toggles, Docker options,
   * resource limits and the access list. Container/port/Palworld changes only
   * apply when the instance is stopped (enforced by the backend).
   */
  import { Plus, X, ShieldAlert, Globe } from '@lucide/svelte';
  import type { AccessEntry, HostInfo, Instance, InstanceCapabilities } from '$types/index';
  import type { EditInstanceForm } from '$lib/instances/forms';
  import { parseMounts } from '$lib/instances/forms';
  import { communityExposureWarning } from '$lib/instances/community';
  import NetworkExposureFields from './NetworkExposureFields.svelte';

  let { editForm = $bindable(), instance, hostInfo, caps, roles, users = [], accessUser = $bindable(''), accessRoles = $bindable(new Set<string>(['viewer'])), onaddaccess, ontogglerole, onsave, onclose }: {
    editForm: EditInstanceForm;
    instance: Instance;
    hostInfo: HostInfo | null;
    /** What this account may change (server-computed; the API re-checks). */
    caps: InstanceCapabilities;
    roles: Array<Record<string, unknown>>;
    /** Panel usernames for the grant dropdown; empty falls back to free text. */
    users?: string[];
    accessUser?: string;
    accessRoles?: Set<string>;
    onaddaccess: () => void;
    ontogglerole: (entry: AccessEntry, role: string) => void;
    onsave: () => void;
    onclose: () => void;
  } = $props();

  /** Set when listing is on but the ports are bound to a private address. */
  const exposure = $derived(communityExposureWarning(editForm.community, editForm.bindIp));
</script>

<div class="modal-overlay" role="dialog" aria-modal="true" tabindex="-1"
     onclick={(e) => { if (e.target === e.currentTarget) onclose(); }}
     onkeydown={(e) => { if (e.key === 'Escape') onclose(); }}>
  <div class="card modal-panel max-w-lg">
    <h2 class="text-sm font-bold text-surface-50 uppercase tracking-wider mb-4">Edit {instance.name}</h2>
    <div class="space-y-3">
      <fieldset disabled={!caps.configure} class="space-y-3 disabled:opacity-60 min-w-0">
        <div>
          <label for="ei-name" class="text-[10px] uppercase tracking-wider text-muted">Name</label>
          <input id="ei-name" bind:value={editForm.name} class="input w-full text-xs mt-1" />
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label for="ei-game-port" class="text-[10px] uppercase tracking-wider text-muted">Game port</label>
            <input id="ei-game-port" bind:value={editForm.port} type="number" class="input w-full text-xs mt-1" />
          </div>
          <div>
            <label for="ei-query-port" class="text-[10px] uppercase tracking-wider text-muted">Query port</label>
            <input id="ei-query-port" bind:value={editForm.queryPort} type="number" class="input w-full text-xs mt-1" />
          </div>
        </div>
        <div class="space-y-1.5 text-xs text-surface-300">
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={editForm.multithreading} class="accent-primary-500" /> Multithreading launch flags
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={editForm.community} class="accent-primary-500" /> Community server listing
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={editForm.enableUe4ss} class="accent-primary-500" /> Enable UE4SS
          </label>
          {#if editForm.enableUe4ss}
            <div class="flex flex-wrap items-center gap-2 pl-6">
              <label class="flex items-center gap-2">
                <span class="text-[10px] uppercase tracking-wider text-muted">UE4SS version</span>
                <input bind:value={editForm.ue4ssVersion} placeholder="4.0.0" class="input w-24 text-xs py-1 font-mono" aria-label="UE4SS version" />
              </label>
              <label class="flex items-center gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={editForm.ue4ssForceUpdate} class="accent-primary-500" />
                <span class="text-[11px]">Force re-download on next start</span>
              </label>
            </div>
            <p class="text-[10px] text-surface-500 pl-6">Version changes reinstall on the next start (the old files are backed up inside the server files). Native mods like PalZones need UE4SS v4.0.0 or newer.</p>
          {/if}
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={editForm.autostart} class="accent-primary-500" /> Start when the panel starts
          </label>
        </div>
        <div class="space-y-1.5">
          <p class="text-[10px] uppercase tracking-wider text-muted">Steam login for game updates</p>
          <p class="text-[10px] text-surface-500 leading-relaxed">
            {#if instance.palworld?.steam_configured}
              A Steam account is saved. Type a new name and password to replace it.
            {:else}
              Optional. SteamCMD logs in anonymously unless an account is set, and Steam sometimes refuses anonymous sessions a brand-new build for hours after a patch. Any Steam account works, including a free one.
            {/if}
          </p>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <input bind:value={editForm.steamUsername} placeholder={instance.palworld?.steam_configured ? 'saved (unchanged)' : 'account name'}
                   autocomplete="off" spellcheck="false" class="input w-full text-xs font-mono" aria-label="Steam account name" />
            <input bind:value={editForm.steamPassword} type="password" placeholder={instance.palworld?.steam_configured ? 'saved (unchanged)' : 'password'}
                   autocomplete="new-password" class="input w-full text-xs" aria-label="Steam password" />
          </div>
          {#if instance.palworld?.steam_configured}
            <label class="flex items-center gap-2 cursor-pointer text-xs text-surface-300">
              <input type="checkbox" bind:checked={editForm.steamClear} class="accent-primary-500" /> Remove the saved login (update anonymously)
            </label>
          {/if}
          <p class="text-[10px] text-surface-500">Kept in the panel's private instance config and never shown again. With Steam Guard on, enter the code under Settings › Server › Update now; the login is then remembered. Can be changed while the server runs.</p>
        </div>
        {#if editForm.community}
          <div class="p-2 border text-[11px] leading-relaxed {exposure ? 'border-warning-600/50 bg-warning-900/20 text-warning-200' : 'border-surface-600/40 bg-surface-900/40 text-surface-300'}">
            <p class="flex items-start gap-2">
              <Globe size={12} class="shrink-0 mt-0.5 {exposure ? 'text-warning-300' : 'text-primary-300'}" />
              <span>Registers the server on Palworld's in-game community list. The game and query ports must be reachable from the internet (forward both, UDP). Takes effect the next time the server starts.</span>
            </p>
            {#if exposure}
              <p class="mt-1">{exposure} Leave <strong>Bind IP</strong> empty to publish on every interface.</p>
            {/if}
          </div>
        {/if}
        {#if !caps.configure}
          <p class="text-[10px] text-muted">You can view these settings but not change them on this instance.</p>
        {/if}
      </fieldset>
      {#if caps.resources}
        <div>
          <label for="ei-image" class="text-[10px] uppercase tracking-wider text-muted">Image (blank = panel default)</label>
          <input id="ei-image" bind:value={editForm.image} class="input w-full text-xs mt-1" />
          <label for="ei-bind-ip" class="block mt-3"><span class="text-[10px] uppercase tracking-wider text-muted">Bind IP (blank = all interfaces)</span>
            <input id="ei-bind-ip" bind:value={editForm.bindIp} placeholder="100.64.0.5 / 127.0.0.1" class="input w-full text-xs mt-1" />
            <span class="block text-[10px] text-surface-500 mt-1">Where Public ports are published. Requires the instance to be stopped to apply.</span>
          </label>
        </div>
        <NetworkExposureFields idPrefix="ei"
          bind:gameExpose={editForm.gameExpose} bind:queryExpose={editForm.queryExpose}
          bind:restExpose={editForm.restExpose} bind:restHostPort={editForm.restHostPort}
          bind:rconExpose={editForm.rconExpose} bind:rconHostPort={editForm.rconHostPort}
          bind:acknowledgeRisk={editForm.acknowledgeRisk}
          bindIp={editForm.bindIp} gamePort={editForm.port} queryPort={editForm.queryPort}
          restContainerPort={instance.network?.rest.container_port ?? 8212}
          rconContainerPort={instance.network?.rcon.container_port ?? 25575}
          rconEnabled={instance.network?.rcon.enabled ?? null}
          before={{ rest: instance.docker?.rest?.expose ?? 'internal', rcon: instance.docker?.rcon?.expose ?? 'internal', bindIp: instance.docker?.bind_ip ?? '' }} />
        <div>
          <label for="ei-mounts" class="text-[10px] uppercase tracking-wider text-muted">Extra bind mounts (one host:container[:opts] per line)</label>
          <textarea id="ei-mounts" bind:value={editForm.mounts} rows="2" class="input w-full text-xs mt-1 font-mono"></textarea>
          {#if parseMounts(editForm.mounts).length > 0}
            <p class="text-[10px] text-warning-400 mt-1 flex items-start gap-1">
              <ShieldAlert size={10} class="shrink-0 mt-0.5" />
              Extra mounts need DOCKER_ALLOW_HOST_MOUNTS on the host.
            </p>
          {/if}
        </div>
        <div>
          <label for="ei-ports" class="text-[10px] uppercase tracking-wider text-muted">Extra published ports (one host[:container][/tcp|udp] per line)</label>
          <textarea id="ei-ports" bind:value={editForm.ports} rows="2" placeholder={'17992/tcp\n17993/tcp\n17994:17993/tcp'} class="input w-full text-xs mt-1 font-mono"></textarea>
          <span class="block text-[10px] text-surface-500 mt-1">Published on the bind IP. Use Network exposure above for the REST API and RCON. <code>host:container</code> maps a host port onto a port inside the container (e.g. <code>17994:17993</code> for PalDefender); the mod's RESTConfig.json must name the <em>container</em> side.</span>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label for="ei-memory" class="text-[10px] uppercase tracking-wider text-muted">Memory limit (MB, blank = ∞)</label>
            <input id="ei-memory" bind:value={editForm.memory} type="number" class="input w-full text-xs mt-1" />
          </div>
          <div>
            <label for="ei-cpus" class="text-[10px] uppercase tracking-wider text-muted">CPU limit (blank = ∞)</label>
            <input id="ei-cpus" bind:value={editForm.cpus} type="number" step="0.5" class="input w-full text-xs mt-1" />
          </div>
        </div>
      {:else}
        <div class="p-2 border border-surface-600/40 bg-surface-900/40 text-[11px] text-surface-300">
          <p class="flex items-start gap-2">
            <ShieldAlert size={12} class="shrink-0 mt-0.5 text-primary-300" />
            <span>CPU, memory and Docker settings are managed by the panel owner.</span>
          </p>
          <p class="mt-1 font-mono text-surface-200">
            Memory: {instance.resources.memory_mb ? `${instance.resources.memory_mb} MB` : 'unlimited'} ·
            CPUs: {instance.resources.cpus ?? 'unlimited'}
          </p>
        </div>
      {/if}

      {#if caps.share}
        <div>
          <p class="text-[10px] uppercase tracking-wider text-muted mb-1">Shared access</p>
            <div class="space-y-1 mb-2">
              {#each editForm.access as entry (entry.user)}
                <div class="flex items-center justify-between gap-2 p-1.5 well text-xs min-w-0">
                  <span class="font-medium text-surface-50 truncate" title={entry.user}>{entry.user}</span>
                  <span class="flex flex-wrap gap-1 justify-end shrink-0">
                    {#each entry.roles as role (role)}
                      <button onclick={() => ontogglerole(entry, role)}
                              class="px-1.5 py-0.5 border text-[10px] uppercase {roles.some((r) => r.name === role) ? 'border-primary-400/60 text-primary-300' : 'border-surface-600/40 text-muted opacity-60'}"
                              title="Toggle role">
                        {role}
                      </button>
                    {/each}
                    <button class="btn btn-ghost btn-icon text-error-300" title="Remove access" onclick={() => (editForm.access = editForm.access.filter((a) => a.user !== entry.user))}>
                      <X size={11} />
                    </button>
                  </span>
                </div>
              {/each}
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-[1fr_auto] gap-2 items-center">
              {#if users.length > 0}
                <select bind:value={accessUser} class="input text-xs py-1.5 min-w-0" aria-label="User to grant access">
                  <option value="" disabled>Choose a user…</option>
                  {#each users as u (u)}
                    <option value={u}>{u}</option>
                  {/each}
                </select>
              {:else}
                <input bind:value={accessUser} class="input text-xs py-1.5 min-w-0" placeholder="username" />
              {/if}
              <button onclick={onaddaccess} disabled={!accessUser}
                      class="btn btn-ghost text-success-300 flex items-center justify-center gap-1.5 disabled:opacity-40 btn-sm">
                <Plus size={12} /> Grant
              </button>
            </div>
            <div class="flex flex-wrap gap-1 mt-2">
              {#each roles as role (role.name as string)}
                <button onclick={() => { const next = new Set(accessRoles); if (next.has(role.name as string)) next.delete(role.name as string); else next.add(role.name as string); accessRoles = next; }}
                        class="px-1.5 py-1 border text-[10px] uppercase {accessRoles.has(role.name as string) ? 'border-primary-400/60 text-primary-300 bg-primary-500/10' : 'border-surface-600/40 text-muted'}">
                  {role.name as string}
                </button>
              {/each}
            </div>
            <p class="text-[10px] text-muted mt-1">You cannot grant a capability you do not hold on this instance yourself.</p>
          </div>
      {/if}
      </div>
    <div class="modal-footer">
      <button onclick={onclose} class="btn btn-ghost btn-sm">Cancel</button>
      <button onclick={onsave} class="btn btn-primary btn-sm">Save</button>
    </div>
  </div>
</div>
