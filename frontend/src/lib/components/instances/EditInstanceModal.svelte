<script lang="ts">
  /**
   * Edit-instance modal: identity, ports, Palworld toggles, Docker options,
   * resource limits and the access list. Container/port/Palworld changes only
   * apply when the instance is stopped (enforced by the backend).
   */
  import { Plus, X, ShieldAlert } from '@lucide/svelte';
  import type { AccessEntry, HostInfo, Instance } from '$types/index';
  import type { EditInstanceForm } from '$lib/instances/forms';
  import { parseMounts } from '$lib/instances/forms';

  let { editForm = $bindable(), instance, hostInfo, roles, accessUser = $bindable(''), accessRoles = $bindable(new Set<string>(['viewer'])), onaddaccess, ontogglerole, onsave, onclose }: {
    editForm: EditInstanceForm;
    instance: Instance;
    hostInfo: HostInfo | null;
    roles: Array<Record<string, unknown>>;
    accessUser?: string;
    accessRoles?: Set<string>;
    onaddaccess: () => void;
    ontogglerole: (entry: AccessEntry, role: string) => void;
    onsave: () => void;
    onclose: () => void;
  } = $props();
</script>

<div class="fixed inset-0 flex items-center justify-center z-50" style="background: rgb(var(--color-overlay) / 0.85); backdrop-filter: blur(4px);" role="dialog" aria-modal="true" tabindex="-1"
     onclick={(e) => { if (e.target === e.currentTarget) onclose(); }}
     onkeydown={(e) => { if (e.key === 'Escape') onclose(); }}>
  <div class="card max-w-lg w-full mx-4 max-h-[90vh] overflow-y-auto">
    <h2 class="text-sm font-bold text-strong uppercase tracking-wider mb-4">Edit {instance.name}</h2>
    <div class="space-y-3">
      <div>
        <label for="ei-name" class="text-[10px] uppercase tracking-wider text-deep-400">Name</label>
        <input id="ei-name" bind:value={editForm.name} class="input w-full text-xs mt-1" />
      </div>
      <div class="grid grid-cols-2 gap-3">
        <div>
          <label for="ei-game-port" class="text-[10px] uppercase tracking-wider text-deep-400">Game port</label>
          <input id="ei-game-port" bind:value={editForm.port} type="number" class="input w-full text-xs mt-1" />
        </div>
        <div>
          <label for="ei-query-port" class="text-[10px] uppercase tracking-wider text-deep-400">Query port</label>
          <input id="ei-query-port" bind:value={editForm.queryPort} type="number" class="input w-full text-xs mt-1" />
        </div>
      </div>
      <div class="space-y-1.5 text-xs text-deep-300">
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={editForm.multithreading} class="accent-pal-500" /> Multithreading launch flags
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={editForm.community} class="accent-pal-500" /> Community server listing
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={editForm.enableUe4ss} class="accent-pal-500" /> Enable UE4SS
        </label>
        <label class="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" bind:checked={editForm.autostart} class="accent-pal-500" /> Start when the panel starts
        </label>
      </div>
      <div>
        <label for="ei-image" class="text-[10px] uppercase tracking-wider text-deep-400">Image (blank = panel default)</label>
        <input id="ei-image" bind:value={editForm.image} class="input w-full text-xs mt-1" />
        <label for="ei-bind-ip" class="block mt-3"><span class="text-[10px] uppercase tracking-wider text-deep-400">Bind IP (blank = all interfaces)</span>
          <input id="ei-bind-ip" bind:value={editForm.bindIp} placeholder="100.64.0.5 / 127.0.0.1" class="input w-full text-xs mt-1" />
          <span class="block text-[10px] text-deep-500 mt-1">Requires the instance to be stopped to apply.</span>
        </label>
      </div>
      <div>
        <label for="ei-mounts" class="text-[10px] uppercase tracking-wider text-deep-400">Extra bind mounts (one host:container[:opts] per line)</label>
        <textarea id="ei-mounts" bind:value={editForm.mounts} rows="2" class="input w-full text-xs mt-1 font-mono"></textarea>
        {#if parseMounts(editForm.mounts).length > 0}
          <p class="text-[10px] text-amber-400 mt-1 flex items-start gap-1">
            <ShieldAlert size={10} class="shrink-0 mt-0.5" />
            Extra mounts need DOCKER_ALLOW_HOST_MOUNTS on the host.
          </p>
        {/if}
      </div>
      <div class="grid grid-cols-2 gap-3">
        <div>
          <label for="ei-memory" class="text-[10px] uppercase tracking-wider text-deep-400">Memory limit (MB, blank = ∞)</label>
          <input id="ei-memory" bind:value={editForm.memory} type="number" class="input w-full text-xs mt-1" />
        </div>
        <div>
          <label for="ei-cpus" class="text-[10px] uppercase tracking-wider text-deep-400">CPU limit (blank = ∞)</label>
          <input id="ei-cpus" bind:value={editForm.cpus} type="number" step="0.5" class="input w-full text-xs mt-1" />
        </div>
      </div>

      {#if instance.id !== 'default'}
        <div>
          <p class="text-[10px] uppercase tracking-wider text-deep-400 mb-1">Access</p>
          <div class="space-y-1 mb-2">
            {#each editForm.access as entry (entry.user)}
              <div class="flex items-center justify-between gap-2 p-1.5 pal-slot text-xs">
                <span class="font-medium text-strong">{entry.user}</span>
                <span class="flex flex-wrap gap-1">
                  {#each entry.roles as role (role)}
                    <button onclick={() => ontogglerole(entry, role)}
                            class="px-1.5 py-0.5 border text-[10px] uppercase {roles.some((r) => r.name === role) ? 'border-pal-400/60 text-pal-300' : 'border-deep-600/40 text-deep-400 opacity-60'}"
                            title="Toggle role">
                      {role}
                    </button>
                  {/each}
                  <button class="btn-ghost p-0.5 text-red-300" title="Remove access" onclick={() => (editForm.access = editForm.access.filter((a) => a.user !== entry.user))}>
                    <X size={11} />
                  </button>
                </span>
              </div>
            {/each}
          </div>
          <div class="flex gap-2 items-center">
            <input bind:value={accessUser} class="input flex-1 text-xs py-1.5" placeholder="username" />
            <div class="flex gap-1">
              {#each roles as role (role.name as string)}
                <button onclick={() => { const next = new Set(accessRoles); if (next.has(role.name as string)) next.delete(role.name as string); else next.add(role.name as string); accessRoles = next; }}
                        class="px-1.5 py-1 border text-[10px] uppercase {accessRoles.has(role.name as string) ? 'border-pal-400/60 text-pal-300' : 'border-deep-600/40 text-deep-400'}">
                  {role.name}
                </button>
              {/each}
            </div>
            <button onclick={onaddaccess} class="btn-ghost p-1.5 text-teal-300" title="Grant access"><Plus size={13} /></button>
          </div>
          <p class="text-[10px] text-deep-400 mt-1">You cannot grant a capability you do not hold on this instance yourself.</p>
        </div>
      {/if}
    </div>
    <div class="flex justify-end gap-2 mt-4">
      <button onclick={onclose} class="btn-ghost text-xs px-3 py-1.5">Cancel</button>
      <button onclick={onsave} class="btn-primary text-xs px-4 py-1.5">Save</button>
    </div>
  </div>
</div>
