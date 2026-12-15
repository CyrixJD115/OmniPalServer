<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { currentUser, userPermissions, isPanelOwner, canManageInfrastructure } from '$stores/auth';
  import { instances, hostInfo, activeInstanceId, loadHost, refreshInstances, switchInstance } from '$stores/instances';
  import type { Instance, AccessEntry, RoleInfo, Exposure, ServicePort } from '$types/index';
  import { Plus, RefreshCw, Layers } from '@lucide/svelte';
  import { goto } from '$app/navigation';
  import { normalizePort, parseMounts, portSpec, toPayload } from '$lib/instances/forms';
  import type { CreateInstanceForm, EditInstanceForm } from '$lib/instances/forms';
  import { defaultExposure, exposureBody } from '$lib/instances/forms';
  import { widenedServices } from '$lib/instances/exposure';
    import HostCapacityCard from '$lib/components/instances/HostCapacityCard.svelte';
  import InstanceCard from '$lib/components/instances/InstanceCard.svelte';
  import CreateInstanceModal from '$lib/components/instances/CreateInstanceModal.svelte';
  import EditInstanceModal from '$lib/components/instances/EditInstanceModal.svelte';
  import DeleteInstanceModal from '$lib/components/instances/DeleteInstanceModal.svelte';
  import UpdateDialog from '$lib/components/updates/UpdateDialog.svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import EmptyState from '$components/ui/EmptyState.svelte';

  let loading = $state(true);
  let acting = $state<string | null>(null);
  let showCreate = $state(false);
  let editing = $state<Instance | null>(null);
  let deleting = $state<Instance | null>(null);
  /** The instance whose game-update dialog is open. */
  let updating = $state<Instance | null>(null);
  let deleteKeepData = $state(false);
  let poll: ReturnType<typeof setInterval> | undefined;

  let form = $state<CreateInstanceForm>(emptyForm());

  function emptyForm(): CreateInstanceForm {
    return {
      name: '',
      gamePort: '',
      queryPort: '',
      bindIp: '',
      memory: '',
      cpus: '',
      image: '',
      mounts: '',
      ports: '',
      autostart: false,
      multithreading: true,
      community: false,
      enableUe4ss: true,
      ...defaultExposure(),
    };
  }
  let editForm = $state<EditInstanceForm>({
    ...defaultExposure(),
    name: '',
    port: '',
    queryPort: '',
    bindIp: '',
    memory: '',
    cpus: '',
    image: '',
    mounts: '',
    ports: '',
    autostart: false,
    multithreading: true,
    community: false,
    enableUe4ss: true,
    ue4ssVersion: '',
    ue4ssForceUpdate: false,
    steamUsername: '',
    steamPassword: '',
    steamClear: false,
    access: [],
  });
  let accessUser = $state('');
  let accessRoles = $state<Set<string>>(new Set(['viewer']));
  let users = $state<string[]>([]);
  let roleCatalog = $state<RoleInfo[]>([]);
  let creating = $state(false);

  onMount(async () => {
    await refreshInstances();
    void loadHost();
    if ($userPermissions.includes('USERS_VIEW')) {
      try { users = ((await api.listUsers()) as { username: string }[]).map((u) => u.username); } catch { /* ignore */ }
    }
    try { roleCatalog = (await api.listRoles()) as never; } catch { /* chips degrade gracefully */ }
    loading = false;
    poll = setInterval(() => void refreshInstances(), 5000);
  });
  onDestroy(() => { if (poll) clearInterval(poll); });

  /**
   * The server computes what this account may do with each instance
   * (`capabilities`); the UI only mirrors it and the API re-checks every
   * request. Older servers without the field fall back to the owner check.
   */
  function caps(i: Instance) {
    return i.capabilities ?? {
      control: $isPanelOwner || i.owner === $currentUser?.username,
      configure: $isPanelOwner,
      resources: $isPanelOwner,
      share: $isPanelOwner || i.owner === $currentUser?.username,
      delete: $isPanelOwner || i.owner === $currentUser?.username,
    };
  }
  function canEdit(i: Instance): boolean {
    const c = caps(i);
    return c.configure || c.resources || c.share;
  }

  async function act(i: Instance, action: string) {
    acting = `${i.id}:${action}`;
    try {
      // Always name the clicked card's instance; an implicitly targeted
      // action would hit whichever instance the panel is viewing.
      const res = await api.instanceAction(i.id, action as never);
      addToast(`${i.name}: ${res.message}`, res.success ? 'success' : 'error');
      setTimeout(() => void refreshInstances(), 1500);
    } catch (e) {
      addToast(`${i.name}: action failed: ${(e as Error).message}`, 'error');
    }
    acting = null;
  }

  async function create() {
    if (!form.name.trim()) { addToast('Name required', 'error'); return; }
    creating = true;
    try {
      const widened = widenedServices(
        { rest: 'internal', rcon: 'internal', bindIp: '' },
        { rest: form.restExpose, rcon: form.rconExpose, bindIp: form.bindIp },
      );
      if ($canManageInfrastructure && widened.length > 0 && !form.acknowledgeRisk) {
        addToast(`Tick the security warning to expose the ${widened.join(' and ')}, or keep it inside Docker only.`, 'error', 8000);
        creating = false;
        return;
      }
      const payload = toPayload({ ...form, name: form.name.trim() }, $canManageInfrastructure);
      const created = await api.createInstance(payload as never);
      addToast(`Instance '${created.name}' created on port ${created.port}`, 'success');
      showNotices(created);
      showCreate = false;
      await refreshInstances();
    } catch (e) {
      addToast(`Create failed: ${(e as Error).message}`, 'error');
    }
    creating = false;
  }

  /** The instance as it was when the editor opened, to diff against. */
  let editOriginal = $state<Instance | null>(null);

  function formOf(i: Instance): EditInstanceForm {
    return {
      name: i.name,
      port: i.port,
      queryPort: i.query_port,
      bindIp: i.docker?.bind_ip ?? '',
      memory: i.resources.memory_mb ?? '',
      cpus: i.resources.cpus ?? '',
      image: i.docker?.image ?? '',
      mounts: (i.docker?.extra_mounts ?? []).join('\n'),
      ports: (i.docker?.extra_ports ?? []).map(portSpec).join('\n'),
      autostart: i.autostart ?? false,
      multithreading: i.palworld?.flags?.multithreading ?? true,
      community: i.palworld?.flags?.community ?? false,
      enableUe4ss: i.palworld?.enable_ue4ss ?? true,
      ue4ssVersion: i.palworld?.ue4ss_version ?? '',
      ue4ssForceUpdate: i.palworld?.ue4ss_force_update ?? false,
      steamUsername: '',
      steamPassword: '',
      steamClear: false,
      access: [...i.access],
      ...exposureOf(i),
    };
  }

  /** The saved exposure of an instance as form fields. */
  function exposureOf(i: Instance) {
    const d = i.docker;
    const service = (s: ServicePort | undefined) => ({
      expose: (s?.expose ?? 'internal') as Exposure,
      port: s && s.expose !== 'internal' && s.host_port ? s.host_port : '',
    });
    const rest = service(d?.rest);
    const rcon = service(d?.rcon);
    return {
      gameExpose: (d?.game_expose ?? 'public') as Exposure,
      queryExpose: (d?.query_expose ?? 'public') as Exposure,
      restExpose: rest.expose,
      restHostPort: rest.port,
      rconExpose: rcon.expose,
      rconHostPort: rcon.port,
      acknowledgeRisk: false,
    };
  }

  /** Security warnings and port-forward notes the API sent back. */
  function showNotices(i: Instance) {
    for (const n of i.notices ?? []) addToast(n.text, n.level === 'danger' ? 'error' : 'info', 12000);
  }

  async function openEdit(i: Instance) {
    // The list can be one poll old, or older after a background tab (polling
    // pauses while hidden). Edit a fresh copy so nothing set elsewhere — the
    // bind IP above all — is silently undone by a stale form.
    let current = i;
    try { current = await api.getInstanceDetail(i.id); } catch { /* edit the listed copy */ }
    editing = current;
    editOriginal = current;
    // The grant form is page-level state shared across edits: start each
    // instance's session clean so a previous selection never leaks in.
    accessUser = '';
    accessRoles = new Set(['viewer']);
    editForm = formOf(current);
  }

  function addAccess() {
    const user = accessUser.trim();
    if (!user) return;
    if (editForm.access.some((a) => a.user === user)) return;
    const roles = [...accessRoles];
    if (roles.length === 0) return;
    editForm.access = [...editForm.access, { user, roles }];
    accessUser = '';
    accessRoles = new Set(['viewer']);
  }

  function toggleEntryRole(entry: AccessEntry, role: string) {
    const roles = entry.roles.includes(role)
      ? entry.roles.filter((r) => r !== role)
      : [...entry.roles, role];
    editForm.access = editForm.access.map((a) =>
      a.user === entry.user ? { ...a, roles } : a
    );
  }

  /**
   * Save only what the user actually changed. The update endpoint patches
   * per top-level key, so leaving the rest out keeps whatever is current on
   * the server — an edit to the name can no longer revert the bind IP, the
   * ports, or an access entry set from elsewhere since the form opened.
   */
  async function saveEdit() {
    if (!editing || !editOriginal) return;
    const o = editOriginal;
    const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
    const body: Record<string, unknown> = {};

    const c = caps(editing);
    const name = editForm.name.trim();
    if (c.configure && name !== o.name) body.name = name;
    const port = Number(editForm.port) || 0;
    if (c.configure && port !== o.port) body.port = port;
    if (c.share && !same(editForm.access, o.access)) body.access = editForm.access;
    if (c.configure && editForm.autostart !== (o.autostart ?? false)) body.autostart = editForm.autostart;

    // Docker options go out together, and only when one of them changed.
    const image = editForm.image.trim() || null;
    const bindIp = editForm.bindIp.trim() || null;
    const mounts = parseMounts(editForm.mounts);
    const ports = parseMounts(editForm.ports).map(normalizePort);
    const exposureNow = exposureBody(editForm);
    const exposureBefore = exposureBody({ ...exposureOf(o) });
    if (c.resources && (
      image !== (o.docker?.image ?? null) ||
      bindIp !== (o.docker?.bind_ip ?? null) ||
      !same(mounts, o.docker?.extra_mounts ?? []) ||
      !same(ports, (o.docker?.extra_ports ?? []).map(portSpec)) ||
      !same(exposureNow, exposureBefore)
    )) {
      body.docker = { image, bind_ip: bindIp, extra_mounts: mounts, extra_ports: ports, ...exposureNow };
      const before = exposureOf(o);
      const widened = widenedServices(
        { rest: before.restExpose, rcon: before.rconExpose, bindIp: o.docker?.bind_ip ?? '' },
        { rest: editForm.restExpose, rcon: editForm.rconExpose, bindIp: editForm.bindIp },
      );
      if (widened.length > 0) {
        if (!editForm.acknowledgeRisk) {
          addToast(`Tick the security warning to expose the ${widened.join(' and ')}, or keep it inside Docker only.`, 'error', 8000);
          return;
        }
        body.acknowledge_exposure_risk = true;
      }
    }

    const queryPort = Number(editForm.queryPort) || 0;
    const multithreading = editForm.multithreading;
    const community = editForm.community;
    const enableUe4ss = editForm.enableUe4ss;
    const ue4ssVersion = editForm.ue4ssVersion.trim();
    const ue4ssForceUpdate = editForm.ue4ssForceUpdate;
    if (c.configure && (
      queryPort !== o.query_port ||
      multithreading !== (o.palworld?.flags?.multithreading ?? true) ||
      community !== (o.palworld?.flags?.community ?? false) ||
      enableUe4ss !== (o.palworld?.enable_ue4ss ?? true) ||
      ue4ssVersion !== (o.palworld?.ue4ss_version ?? '') ||
      ue4ssForceUpdate !== (o.palworld?.ue4ss_force_update ?? false)
    )) {
      body.palworld = {
        query_port: queryPort || undefined,
        flags: { multithreading, community },
        enable_ue4ss: enableUe4ss,
        ...(ue4ssVersion && ue4ssVersion !== (o.palworld?.ue4ss_version ?? '')
          ? { ue4ss_version: ue4ssVersion, ue4ss_force_update: true }
          : {}),
        ...(ue4ssForceUpdate !== (o.palworld?.ue4ss_force_update ?? false)
          ? { ue4ss_force_update: ue4ssForceUpdate }
          : {}),
      };
    }

    // The Steam login is write-only: nothing is sent unless it was typed in
    // or removed. It never needs the instance stopped.
    const steamUsername = editForm.steamUsername.trim();
    const steamPassword = editForm.steamPassword;
    if (c.configure && (steamUsername || steamPassword || editForm.steamClear)) {
      body.palworld = {
        ...((body.palworld as Record<string, unknown> | undefined) ?? {}),
        ...(editForm.steamClear && !steamUsername ? { steam_clear: true } : {}),
        ...(steamUsername ? { steam_username: steamUsername } : {}),
        ...(steamPassword ? { steam_password: steamPassword } : {}),
      };
    }

    if (c.resources) {
      const memory = editForm.memory === '' ? null : Number(editForm.memory);
      if (memory !== (o.resources.memory_mb ?? null)) body.memory_mb = memory;
      const cpus = editForm.cpus === '' ? null : Number(editForm.cpus);
      if (cpus !== (o.resources.cpus ?? null)) body.cpus = cpus;
    }

    if (Object.keys(body).length === 0) {
      addToast('Nothing to save: no changes', 'info');
      editing = null;
      return;
    }
    try {
      const updated = await api.updateInstance(editing.id, body);
      addToast('Instance updated', 'success');
      if (body.docker) showNotices(updated);
      editing = null;
      await refreshInstances();
    } catch (e) {
      addToast(`Update failed: ${(e as Error).message}`, 'error');
    }
  }

  async function remove() {
    if (!deleting) return;
    try {
      const res = await api.deleteInstance(deleting.id, deleteKeepData);
      addToast(res.message ?? 'Instance deleted', 'success');
      if ($activeInstanceId === deleting.id) switchInstance('');
      deleting = null;
      deleteKeepData = false;
      await refreshInstances();
    } catch (e) {
      addToast(`Delete failed: ${(e as Error).message}`, 'error');
    }
  }

  function open(i: Instance) {
    switchInstance(i.id);
    goto('/console');
  }

  let hostPercent = $derived($hostInfo ? Math.min(100, $hostInfo.memory_percent) : 0);
  let diskPercent = $derived($hostInfo?.disk_percent ? Math.min(100, $hostInfo.disk_percent) : 0);
</script>

<div class="page">
  <PageHeader title="Instances" subtitle="Every server this panel runs">
    {#snippet actions()}
      <button type="button" onclick={() => { void refreshInstances(); void loadHost(); }} class="btn btn-neutral btn-sm gap-2">
        <RefreshCw size={13} /> Refresh
      </button>
      {#if $userPermissions.includes('INSTANCES_CREATE')}
        <button type="button" onclick={() => { form = emptyForm(); showCreate = true; }} class="btn btn-primary btn-sm gap-2">
          <Plus size={13} /> New instance
        </button>
      {/if}
    {/snippet}
  </PageHeader>

  {#if $userPermissions.includes('SERVER_VIEW') && $hostInfo && ($hostInfo.overcommit.memory_exceeded || $hostInfo.overcommit.cpu_exceeded)}
    <Callout tone={($hostInfo.overcommit.memory_exceeded && $hostInfo.memory_percent > 90) ? 'danger' : 'warning'}>
      <p class="mb-1 font-semibold">Overcommitment warning</p>
      <ul class="list-disc space-y-1 pl-4">
        {#if $hostInfo.overcommit.memory_warning}<li>{$hostInfo.overcommit.memory_warning}</li>{/if}
        {#if $hostInfo.overcommit.cpu_warning}<li>{$hostInfo.overcommit.cpu_warning}</li>{/if}
      </ul>
      <p class="mt-2 text-xs opacity-80">Warnings are advisory; per-instance limits stay enforced. Lower allocations or raise the host reserve (HOST_RESERVE_MB / config.toml).</p>
    </Callout>
  {/if}

  {#if $userPermissions.includes('SERVER_VIEW') && $hostInfo}
    <HostCapacityCard hostInfo={$hostInfo} memoryPercent={hostPercent} diskPercent={diskPercent} />
  {/if}

  <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
    {#each $instances as i (i.id)}
      <InstanceCard instance={i}
                    active={$activeInstanceId === i.id}
                    acting={acting}
                    canAct={caps(i).control}
                    canEdit={canEdit(i)}
                    canDelete={caps(i).delete}
                    roleCatalog={roleCatalog}
                    onact={(action) => act(i, action)}
                    onopen={() => open(i)}
                    onedit={() => openEdit(i)}
                    ondelete={() => { deleting = i; deleteKeepData = false; }}
                    onupdate={() => (updating = i)} />
    {:else}
      {#if loading}
        <div class="card col-span-full h-24 animate-pulse"></div>
      {:else}
        <EmptyState icon={Layers} title="No instances yet">
          {#if $userPermissions.includes('INSTANCES_CREATE')}<p>Create one to get started.</p>{:else}<p>None of the instances on this host are shared with this account.</p>{/if}
        </EmptyState>
      {/if}
    {/each}
  </div>
</div>

<!-- Create modal -->
{#if showCreate}
  <CreateInstanceModal bind:form hostInfo={$hostInfo} creating={creating}
                       canSetResources={$canManageInfrastructure}
                       oncreate={create} onclose={() => (showCreate = false)} />
{/if}

<!-- Edit modal -->
{#if editing}
  <EditInstanceModal bind:editForm instance={editing} hostInfo={$hostInfo}
                     caps={caps(editing)}
                     roles={roleCatalog as unknown as Array<Record<string, unknown>>}
                     users={users}
                     bind:accessUser bind:accessRoles
                     onaddaccess={addAccess} ontogglerole={toggleEntryRole}
                     onsave={saveEdit} onclose={() => (editing = null)} />
{/if}

<!-- Delete modal -->
{#if deleting}
  <DeleteInstanceModal instance={deleting} bind:keepData={deleteKeepData}
                       onremove={remove} onclose={() => (deleting = null)} />
{/if}

{#if updating}
  <UpdateDialog instanceId={updating.id} instanceName={updating.name} onclose={() => { updating = null; void refreshInstances(); }} />
{/if}
