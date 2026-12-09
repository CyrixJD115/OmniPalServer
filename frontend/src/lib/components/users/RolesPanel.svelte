<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { userPermissions } from '$stores/auth';
  import {
    PERM_GROUPS, hexColor, COLOR_PRESETS, isInstancePermission, allKnownPermissions,
  } from '$lib/permissions';
  import type { RoleInfo } from '$types/index';
  import {
    Plus, Pencil, Copy, Trash2, ChevronUp, ChevronDown, Save, Star, Users2, Check, RefreshCw, Shield
  } from '@lucide/svelte';

  let roles = $state<RoleInfo[]>([]);
  let loading = $state(true);
  let editing = $state<null | {
    name: string;               // '' while creating
    display_name: string;
    description: string;
    color: string;
    permissions: Set<string>;
    position: number;
    is_default: boolean;
    duplicate_of: string;
  }>(null);
  let deleting = $state<RoleInfo | null>(null);
  let busy = $state(false);

  const canManage = $derived($userPermissions.includes('ROLES_MANAGE'));
  const totalPerms = allKnownPermissions().length;
  const instancePermCount = $derived(
    editing ? [...editing.permissions].filter(isInstancePermission).length : 0
  );
  const sorted = $derived(
    [...roles].sort((a, b) => b.position - a.position || a.name.localeCompare(b.name))
  );

  onMount(loadRoles);

  async function loadRoles() {
    loading = true;
    try { roles = (await api.listRoles()) as never; }
    catch (e: any) { addToast(`Failed: ${e.message}`, 'error'); }
    loading = false;
  }

  function openCreate() {
    const lowest = sorted.length ? sorted[sorted.length - 1].position : 0;
    editing = {
      name: '', display_name: '', description: '', color: '5865F2',
      permissions: new Set(), position: lowest - 1, is_default: false,
      duplicate_of: '',
    };
  }

  function openEdit(r: RoleInfo) {
    editing = {
      name: r.name,
      display_name: r.display_name,
      description: r.description ?? '',
      color: r.color || '99AAB5',
      permissions: new Set(r.permissions),
      position: r.position,
      is_default: r.is_default,
      duplicate_of: '',
    };
  }

  function openDuplicate(r: RoleInfo) {
    editing = {
      name: '', display_name: `${r.display_name} copy`,
      description: r.description ?? '', color: r.color || '99AAB5',
      permissions: new Set(r.permissions), position: r.position,
      is_default: false, duplicate_of: r.name,
    };
  }

  function toggle(perm: string) {
    if (!editing) return;
    const next = new Set(editing.permissions);
    if (next.has(perm)) next.delete(perm); else next.add(perm);
    editing.permissions = next;
  }

  function setGroup(perms: string[], on: boolean) {
    if (!editing) return;
    const next = new Set(editing.permissions);
    for (const p of perms) (on ? next.add(p) : next.delete(p));
    editing.permissions = next;
  }

  async function uniqueCopyName(source: string): Promise<string> {
    const taken = new Set(roles.map((r) => r.name));
    let candidate = `${source}-copy`;
    for (let i = 2; taken.has(candidate); i++) candidate = `${source}-copy-${i}`;
    return candidate;
  }

  async function save() {
    if (!editing || busy) return;
    if (!editing.name && !editing.duplicate_of) {
      addToast('Give the role a key name (a-z, 0-9, dashes)', 'error');
      return;
    }
    busy = true;
    const body: Record<string, unknown> = {
      display_name: editing.display_name || editing.name,
      description: editing.description,
      color: editing.color,
      permissions: [...editing.permissions],
      is_default: editing.is_default,
    };
    try {
      if (editing.name) {
        await api.updateRole(editing.name, body);
      } else {
        const name = editing.duplicate_of
          ? await uniqueCopyName(editing.duplicate_of)
          : editing.name.trim().toLowerCase().replace(/[^a-z0-9-]+/g, '-').replace(/^-+|-+$/g, '');
        if (!name) throw new Error('Key name required');
        await api.createRole({
          name,
          display_name: editing.display_name || name,
          description: editing.description,
          color: editing.color,
          permissions: [...editing.permissions],
          is_default: editing.is_default,
          duplicate_of: editing.duplicate_of || undefined,
        });
      }
      addToast('Role saved', 'success');
      editing = null;
      await loadRoles();
    } catch (e: any) { addToast(`Save failed: ${e.message}`, 'error'); }
    busy = false;
  }

  async function move(r: RoleInfo, dir: -1 | 1) {
    const idx = sorted.findIndex((x) => x.name === r.name);
    const swap = idx + dir;
    if (swap < 0 || swap >= sorted.length) return;
    const a = sorted[idx], b = sorted[swap];
    try {
      await api.updateRole(a.name, { position: b.position });
      await api.updateRole(b.name, { position: a.position });
      await loadRoles();
    } catch (e: any) { addToast(`Reorder failed: ${e.message}`, 'error'); }
  }

  async function remove() {
    if (!deleting || busy) return;
    busy = true;
    try {
      await api.deleteRole(deleting.name);
      addToast(`Deleted ${deleting.display_name}`, 'success');
      deleting = null;
      await loadRoles();
    } catch (e: any) { addToast(`Delete failed: ${e.message}`, 'error'); }
    busy = false;
  }
</script>

<div class="space-y-4">
  <div class="flex items-center justify-between">
    <div></div>
    <div class="flex gap-2">
      <button onclick={loadRoles} class="btn btn-neutral btn-sm" title="Refresh"><RefreshCw size={12} /></button>
      {#if canManage}
        <button onclick={openCreate} class="btn btn-primary flex items-center gap-1.5 btn-sm">
          <Plus size={12} /> New Role
        </button>
      {/if}
    </div>
  </div>

  <p class="text-[10px] text-muted uppercase tracking-wider">
    One role catalog for everything: panel permissions are global; shares on the Instances page
    grant these same roles on one instance. Permissions combine across roles — a user holds the
    union of every role they have.
  </p>

  {#if loading}
    <div class="card py-6 text-center text-xs text-muted uppercase tracking-wider">Loading roles…</div>
  {:else}
    <div class="space-y-1.5">
      {#each sorted as r (r.name)}
        <div class="card p-3! flex items-center gap-3">
          <span class="w-3.5 h-3.5 shrink-0 border border-black/30 shadow-block" style="background:{hexColor(r.color)}"></span>
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2 flex-wrap">
              <span class="text-sm font-bold uppercase tracking-wider" style="color:{hexColor(r.color)}">{r.display_name}</span>
              <span class="text-[10px] text-muted font-mono">@{r.name}</span>
              {#if r.grants_owner}<span class="chip chip-warning py-0! px-1.5! text-[9px]!">owner</span>{/if}
              {#if r.builtin}<span class="chip chip-primary py-0! px-1.5! text-[9px]!">built-in</span>{/if}
              {#if r.is_default}<span class="chip chip-success py-0! px-1.5! text-[9px]!"><Star size={9} class="inline -mt-0.5" /> default</span>{/if}
            </div>
            {#if r.description}
              <p class="text-[11px] text-muted mt-0.5 truncate">{r.description}</p>
            {/if}
          </div>
          <div class="hidden sm:flex items-center gap-1.5 text-[10px] text-muted uppercase tracking-wider shrink-0">
            <Users2 size={11} /> {r.user_count ?? 0}
            <span class="text-surface-500">·</span>
            {r.permissions.length}/{totalPerms} perms
          </div>
          {#if canManage}
            <div class="flex items-center gap-0.5 shrink-0">
              <button onclick={() => move(r, 1)} disabled={sorted.indexOf(r) === 0} class="btn btn-ghost p-1.5!" title="Move up"><ChevronUp size={13} /></button>
              <button onclick={() => move(r, -1)} disabled={sorted.indexOf(r) === sorted.length - 1} class="btn btn-ghost p-1.5!" title="Move down"><ChevronDown size={13} /></button>
              <button onclick={() => openEdit(r)} class="btn btn-ghost p-1.5! text-primary-400" title="Edit"><Pencil size={12} /></button>
              <button onclick={() => openDuplicate(r)} class="btn btn-ghost p-1.5!" title="Duplicate"><Copy size={12} /></button>
              {#if !r.builtin}
                <button onclick={() => deleting = r} class="btn btn-ghost p-1.5! text-error-400" title="Delete"><Trash2 size={12} /></button>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

{#if editing}
  <div class="modal-overlay" role="dialog" aria-modal="true" tabindex="-1"
       onclick={(e) => { if (e.target === e.currentTarget) editing = null; }}
       onkeydown={(e) => { if (e.key === 'Escape') editing = null; }}>
    <div class="card modal-panel max-w-2xl">
      <h2 class="text-sm font-bold text-surface-50 uppercase tracking-wider mb-1">
        {editing.name ? `Edit @${editing.name}` : editing.duplicate_of ? `Duplicate @${editing.duplicate_of}` : 'New Role'}
      </h2>
      <p class="text-[10px] text-muted mb-4">
        {instancePermCount} of {editing.permissions.size} selected permissions apply per-instance
        when this role is used in an instance share.
      </p>
      <div class="space-y-3">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          {#if !editing.name}
            <label class="block">
              <span class="text-[10px] uppercase tracking-wider text-muted">Key name</span>
              <input bind:value={editing.name} placeholder="my-role" class="input w-full text-xs mt-1 font-mono"
                     oninput={(e) => { const t = e.currentTarget; t.value = t.value.toLowerCase().replace(/[^a-z0-9-]+/g, '-'); }} />
            </label>
          {:else}
            <label class="block">
              <span class="text-[10px] uppercase tracking-wider text-muted">Key</span>
              <input value={editing.name} disabled class="input w-full text-xs mt-1 font-mono opacity-60" />
            </label>
          {/if}
          <label class="block">
            <span class="text-[10px] uppercase tracking-wider text-muted">Display name</span>
            <input bind:value={editing.display_name} placeholder="My Role" class="input w-full text-xs mt-1" />
          </label>
        </div>
        <label class="block">
          <span class="text-[10px] uppercase tracking-wider text-muted">Description</span>
          <input bind:value={editing.description} placeholder="What is this role for?" class="input w-full text-xs mt-1" />
        </label>
        <div>
          <span class="text-[10px] uppercase tracking-wider text-muted">Color</span>
          <div class="flex items-center gap-1.5 mt-1 flex-wrap">
            {#each COLOR_PRESETS as c (c)}
              <button onclick={() => editing!.color = c} aria-label="Color {c}"
                      class="w-6 h-6 border-2 {editing.color === c ? 'border-surface-50' : 'border-black/30'}"
                      style="background:#{c}"></button>
            {/each}
            <input value={editing.color} maxlength="6" class="input w-24 text-xs font-mono py-1"
                   oninput={(e) => { editing!.color = e.currentTarget.value.toUpperCase().replace(/[^0-9A-F]/g, ''); }} />
            <span class="w-5 h-5 border border-black/30" style="background:{hexColor(editing.color)}"></span>
          </div>
        </div>
        <div class="flex items-center justify-between border border-surface-600/40 bg-surface-900/40 px-3 py-2">
          <span class="text-xs text-surface-300">Default role for new users</span>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" class="accent-primary-500 w-4 h-4" checked={editing.is_default}
                   onchange={(e) => editing!.is_default = e.currentTarget.checked} />
            <span class="text-xs">{editing.is_default ? 'Default' : 'Not default'}</span>
          </label>
        </div>
        <div>
          <div class="flex items-center justify-between mb-1.5">
            <span class="text-[10px] uppercase tracking-wider text-muted">Permissions</span>
            <span class="text-[10px] font-mono text-surface-300">{editing.permissions.size}/{totalPerms} · {instancePermCount} per-instance</span>
          </div>
          <div class="space-y-2">
            {#each PERM_GROUPS as group (group.label)}
              <div class="border border-surface-600/40 bg-surface-900/40">
                <div class="flex items-center justify-between px-3 py-1.5 border-b border-surface-600/30">
                  <div>
                    <span class="text-xs font-bold uppercase tracking-wider text-surface-50">{group.label}</span>
                    <span class="text-[10px] text-muted ml-2">{group.hint}</span>
                  </div>
                  <button onclick={() => {
                      const perms = group.perms.map((p) => p.perm);
                      const allOn = perms.every((p) => editing!.permissions.has(p));
                      setGroup(perms, !allOn);
                    }}
                    class="text-[10px] uppercase tracking-wider text-primary-300 hover:text-primary-200">
                    toggle all
                  </button>
                </div>
                <div class="p-2 grid grid-cols-1 sm:grid-cols-2 gap-1">
                  {#each group.perms as pm (pm.perm)}
                    <button onclick={() => toggle(pm.perm)} role="checkbox" aria-checked={editing.permissions.has(pm.perm)}
                            class={"flex items-start gap-2 text-left px-2 py-1.5 transition-colors " + (editing.permissions.has(pm.perm)
                              ? 'bg-primary-500/10 border border-primary-500/40'
                              : 'border border-transparent hover:bg-surface-700/40')}>
                      <span class="mt-0.5 w-3.5 h-3.5 shrink-0 border flex items-center justify-center {editing.permissions.has(pm.perm) ? 'bg-primary-500 border-primary-400' : 'border-surface-500'}">
                        {#if editing.permissions.has(pm.perm)}<Check size={11} class="text-white" />{/if}
                      </span>
                      <span class="min-w-0">
                        <span class="text-xs text-surface-50 block leading-tight">{pm.label}</span>
                        <span class="text-[10px] text-muted block leading-tight">{pm.hint}</span>
                      </span>
                    </button>
                  {/each}
                </div>
              </div>
            {/each}
          </div>
          <p class="text-[10px] text-muted mt-2">
            Permissions are additive: members hold the union of all their roles. Security rules
            (quotas, owner-only actions) sit outside this list and cannot be bypassed by combinations.
          </p>
        </div>
        <div class="modal-footer">
          <button onclick={() => editing = null} class="btn btn-neutral btn-sm">Cancel</button>
          <button onclick={save} disabled={busy} class="btn btn-primary flex items-center gap-1.5 btn-sm">
            <Save size={12} /> {busy ? 'Saving…' : 'Save Role'}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}

{#if deleting}
  <div class="modal-overlay" role="dialog" aria-modal="true" tabindex="-1"
       onclick={(e) => { if (e.target === e.currentTarget) deleting = null; }}
       onkeydown={(e) => { if (e.key === 'Escape') deleting = null; }}>
    <div class="card modal-panel max-w-sm">
      <h2 class="text-sm font-bold text-surface-50 uppercase tracking-wider mb-2 flex items-center gap-2"><Shield size={14} /> Delete Role</h2>
      <p class="text-xs text-surface-300 mb-4">
        Delete <strong>@{deleting.name}</strong>? Users holding it keep every other role; instance
        shares lose this role's permissions.
      </p>
      <div class="flex justify-end gap-2">
        <button onclick={() => deleting = null} class="btn btn-neutral btn-sm">Cancel</button>
        <button onclick={remove} disabled={busy} class="btn btn-danger btn-sm">{busy ? 'Deleting…' : 'Delete'}</button>
      </div>
    </div>
  </div>
{/if}
