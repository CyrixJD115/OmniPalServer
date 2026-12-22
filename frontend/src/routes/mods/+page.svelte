<script lang="ts">
  /**
   * Mods: UE4SS script mods (Win64/Mods/ + mods.txt), logic mods (.pak in
   * LogicMods/) and native/proxy DLL mods (loose in Win64/). Uploads are
   * auto-classified server-side; toggles rewrite mods.txt.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId, activePermissions, refreshInstances } from '$stores/instances';
  import { serverStatus } from '$stores/index';
  import type { Ue4ssMod, LogicMod, NativeMod } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { Puzzle, Upload, RefreshCw, Trash2, Play, Pause, Info } from '@lucide/svelte';
  import PageHeader from '$components/ui/PageHeader.svelte';
  import Tabs from '$components/ui/Tabs.svelte';
  import { page } from '$app/state';
  import { tabId } from '$lib/urlTabs';
  import Callout from '$components/ui/Callout.svelte';
  import type { TabItem } from '$components/ui/types';
  import { Package, Cog } from '@lucide/svelte';

  type Tab = 'script' | 'logic' | 'native';
  let ue4ss = $state<{ enabled: boolean; version: string; runtime_version: string | null; installed: boolean; mods: Ue4ssMod[] } | null>(null);
  let logic = $state<LogicMod[]>([]);
  let native = $state<NativeMod[]>([]);
  let loading = $state(true);

  /** Shipped with UE4SS 3.0.1; dimmed rows for these are stock defaults,
   *  not user damage. */
  const UE4SS_STOCK = [
    'CheatManagerEnablerMod',
    'SplitScreenMod',
    'LineTraceMod',
    'ActorDumperMod',
    'jsbLuaProfilerMod',
    'BPModLoaderMod',
    'Keybinds',
  ];
  let uploading = $state(false);
  let uploadProgress = $state(0);
  let fileInput = $state<HTMLInputElement | null>(null);

  const canManage = $derived($activePermissions.includes('MODS_MANAGE'));

  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    loading = true;
    void load(mine);
  });

  async function load(mine: number) {
    try {
      const r = await api.getMods();
      if (mine !== epoch) return;
      ue4ss = r.ue4ss;
      logic = r.logic;
      native = r.native;
    } catch (e: any) {
      if (mine === epoch) addToast(`Failed to load mods: ${e.message}`, 'error');
    } finally {
      if (mine === epoch) loading = false;
    }
  }

  async function toggle(m: Ue4ssMod) {
    try {
      const r = await api.enableMod(m.name, !m.enabled);
      addToast(r.message, 'success');
      await Promise.all([load(epoch), refreshInstances()]);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
  }

  async function remove(kind: 'script' | 'logic' | 'native', name: string) {
    if (!confirm(`Remove ${kind} mod '${name}'? This deletes its files.`)) return;
    try {
      const r = await api.deleteMod(kind, name);
      addToast(r.message, 'success');
      await Promise.all([load(epoch), refreshInstances()]);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
  }

  async function upload(file: File) {
    uploading = true;
    uploadProgress = 0;
    try {
      const r = await api.uploadMod(file);
      addToast(`${r.message} (${r.report.files} files)`, 'success');
      await Promise.all([load(epoch), refreshInstances()]);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
    uploading = false;
    uploadProgress = 0;
  }

  function onPick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file) void upload(file);
  }

  const running = $derived($serverStatus.status === 'running');
  // The UE4SS runtime the server files actually carry, when known: the
  // container installer writes `.ue4ss-version`. A pre-marker runtime is a
  // ≤ 3.0.1-era install — exactly the case where modern native mods fail
  // with an undiagnosable missing-import abort.
  const runtimeNote = $derived.by(() => {
    if (!ue4ss) return null;
    if (!ue4ss.installed) return null;
    const configured = ue4ss.version;
    if (!ue4ss.runtime_version) {
      return { stale: parseInt(configured) >= 4, text: `runtime version unknown (pre-marker install, likely v3.0.1)` };
    }
    if (ue4ss.runtime_version !== configured) {
      return { stale: true, text: `runtime is v${ue4ss.runtime_version} but this instance is set to v${configured} — restart with UE4SS force-update (or next start) to switch` };
    }
    if (parseInt(ue4ss.runtime_version) < 4 && ue4ss.mods.length >= 0) {
      return { stale: true, text: `v${ue4ss.runtime_version} cannot load modern native mods (PalZones-style DLLs need v4.0.0+) — set the UE4SS version to 4.0.0 and restart` };
    }
    return { stale: false, text: `runtime v${ue4ss.runtime_version}` };
  });
  const tabs = $derived<TabItem<Tab>[]>([
    { id: 'script', label: 'UE4SS', icon: Package, count: ue4ss?.mods.length ?? 0 },
    { id: 'logic', label: 'Logic (.pak)', icon: Puzzle, count: logic.length },
    { id: 'native', label: 'Native DLL', icon: Cog, count: native.length },
  ]);
  // `/mods?tab=logic`
  const tab = $derived(tabId(page.url, tabs));
</script>

<div class="page">
  <PageHeader title="Mods" subtitle={`${ue4ss?.installed ? `UE4SS v${ue4ss.version}` : 'UE4SS not installed (installs on next start when enabled)'} · restart to apply changes`}>
    {#snippet meta()}
      {#if runtimeNote}
        <p class="mt-1 flex items-center gap-1.5 text-xs {runtimeNote.stale ? 'text-warning-300' : 'text-success-300'}">
          <Info size={12} class="shrink-0" /> {runtimeNote.text}
        </p>
      {/if}
    {/snippet}
    {#snippet actions()}
      <button type="button" onclick={() => load(epoch)} class="btn btn-ghost btn-icon" title="Refresh"><RefreshCw size={14} /></button>
      {#if canManage}
        <button type="button" onclick={() => fileInput?.click()} disabled={uploading} class="btn btn-primary btn-sm gap-2">
          <Upload size={13} /> {uploading ? `Uploading ${Math.round(uploadProgress * 100)}%` : 'Upload archive'}
        </button>
        <input type="file" class="hidden" accept=".zip,.pak,.dll" bind:this={fileInput} onchange={onPick} />
      {/if}
    {/snippet}
  </PageHeader>

  {#if !canManage}
    <Callout tone="info">Read-only: you need <code>MODS_MANAGE</code> to change mods.</Callout>
  {/if}

  <Tabs {tabs} param="tab" label="Mod kinds" />


  {#if loading}
    <div class="card h-40 flex items-center justify-center text-muted text-xs"><Puzzle size={16} class="mr-2" /> Loading…</div>
  {:else if tab === 'script'}
    <div class="card">
      {#each ue4ss?.mods ?? [] as m (m.name)}
        <div class="flex items-center gap-3 p-2 border-b border-surface-700/20 last:border-0 text-xs">
          <span class="w-7 h-7 shrink-0 flex items-center justify-center rounded-sm {m.orphan ? 'bg-warning-500/20 text-warning-300' : m.enabled ? 'bg-success-500/20 text-success-300' : 'bg-surface-700/50 text-muted'}"><Puzzle size={13} /></span>
          <span class="min-w-0 flex-1">
            <span class="block font-medium text-surface-50 truncate">{m.name}</span>
            <span class="text-[10px] {m.orphan ? 'text-warning-300' : 'text-muted'}">
              {#if m.orphan}
                in mods.txt but no folder — remove it from mods.txt to clear this row
              {:else}
                {formatBytes(m.size_bytes)}{#if !m.listed} · not in mods.txt (disabled){:else if UE4SS_STOCK.includes(m.name)} · UE4SS stock mod{/if}{#if m.has_enabled_txt} · enabled.txt{/if}
              {/if}
            </span>
          </span>
          {#if canManage}
            <button onclick={() => toggle(m)} class="btn btn-ghost btn-icon {m.enabled ? 'text-warning-300' : 'text-success-300'}"
                    title={m.enabled ? 'Disable (mods.txt : 0)' : 'Enable (mods.txt : 1)'}>
              {#if m.enabled}<Pause size={13} />{:else}<Play size={13} />{/if}
            </button>
            <button onclick={() => remove('script', m.name)} class="btn btn-ghost btn-icon text-error-300" title="Delete mod folder"><Trash2 size={13} /></button>
          {/if}
        </div>
      {:else}
        <p class="text-muted text-center py-6 text-xs">
          No UE4SS mods. Upload a mod zip (a folder with <code>scripts/main.lua</code> or a flat <code>scripts/</code> layout) — it lands in <code>Mods/</code>.
        </p>
      {/each}
    </div>
  {:else if tab === 'logic'}
    <div class="card">
      {#each logic as m (m.name)}
        <div class="flex items-center gap-3 p-2 border-b border-surface-700/20 last:border-0 text-xs">
          <span class="min-w-0 flex-1 font-medium text-surface-50 truncate">{m.name}</span>
          <span class="text-[10px] text-muted">{formatBytes(m.size_bytes)}</span>
          {#if canManage}
            <button onclick={() => remove('logic', m.name)} class="btn btn-ghost btn-icon text-error-300"><Trash2 size={13} /></button>
          {/if}
        </div>
      {:else}
        <p class="text-muted text-center py-6 text-xs">
          No logic mods. UE4SS Blueprint mods (.pak) go to <code>Pal/Content/Paks/LogicMods</code>.
        </p>
      {/each}
    </div>
  {:else}
    <div class="card">
      {#if native.length === 0}
        <p class="text-muted text-center py-6 text-xs">
          No native mods. Proxy-DLL mods (e.g. PalDefender) live directly in <code>Pal/Binaries/Win64/</code>, like on a bare-metal server;
          the server loads the known proxy names (d3d9, d3d11, dinput8, dxgi, winhttp, version, winmm, xinput1_3) on start.
        </p>
      {:else}
        {#each native as m (m.name)}
          <div class="flex items-center gap-3 p-2 border-b border-surface-700/20 last:border-0 text-xs">
            <span class="min-w-0 flex-1 font-medium text-surface-50 truncate">{m.name}{m.is_dir ? '/' : ''}</span>
            <span class="text-[10px] text-muted">{m.is_dir ? 'folder' : formatBytes(m.size_bytes)}</span>
            {#if canManage}
              <button onclick={() => remove('native', m.name)} class="btn btn-ghost btn-icon text-error-300"><Trash2 size={13} /></button>
            {/if}
          </div>
        {/each}
      {/if}
    </div>
  {/if}

  {#if running}
    <p class="text-[11px] text-warning-300 flex items-center gap-1.5"><Info size={12} /> The server is running — restart to load mod changes.</p>
  {/if}
</div>
