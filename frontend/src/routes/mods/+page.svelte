<script lang="ts">
  /**
   * Mods: UE4SS script mods (Win64/Mods/ + mods.txt), logic mods (.pak in
   * LogicMods/) and native/proxy DLL mods (loose in Win64/). Uploads are
   * auto-classified server-side; toggles rewrite mods.txt.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { userPermissions } from '$stores/auth';
  import { activeInstanceId } from '$stores/instances';
  import { serverStatus } from '$stores/index';
  import type { Ue4ssMod, LogicMod, NativeMod } from '$types/index';
  import { formatBytes } from '$lib/utils';
  import { Puzzle, Upload, RefreshCw, Trash2, Play, Pause, Info } from '@lucide/svelte';

  type Tab = 'script' | 'logic' | 'native';
  let tab = $state<Tab>('script');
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

  const canManage = $derived($userPermissions.includes('MODS_MANAGE'));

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
      await load(epoch);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
  }

  async function remove(kind: 'script' | 'logic' | 'native', name: string) {
    if (!confirm(`Remove ${kind} mod '${name}'? This deletes its files.`)) return;
    try {
      const r = await api.deleteMod(kind, name);
      addToast(r.message, 'success');
      await load(epoch);
    } catch (e: any) { addToast(e.message.replace(/^API Error \d+: /, ''), 'error'); }
  }

  async function upload(file: File) {
    uploading = true;
    uploadProgress = 0;
    try {
      const r = await api.uploadMod(file);
      addToast(`${r.message} (${r.report.files} files)`, 'success');
      await load(epoch);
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
  const tabs = $derived([
    { id: 'script' as const, label: 'UE4SS', count: ue4ss?.mods.length ?? 0 },
    { id: 'logic' as const, label: 'Logic (.pak)', count: logic.length },
    { id: 'native' as const, label: 'Native DLL', count: native.length },
  ] as const);
</script>

<div class="space-y-4">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <h1 class="text-lg font-bold text-strong uppercase tracking-widest">Mods</h1>
      <div class="accent-divider mt-2 w-32"></div>
      <p class="text-[11px] text-deep-400 mt-1">
        {ue4ss?.installed ? `UE4SS v${ue4ss.version}` : 'UE4SS not installed (installs on next start when enabled)'} · restart to apply changes
      </p>
      {#if runtimeNote}
        <p class="text-[11px] mt-1 flex items-center gap-1.5 {runtimeNote.stale ? 'text-yellow-400' : 'text-teal-400'}">
          <Info size={12} class="shrink-0" /> {runtimeNote.text}
        </p>
      {/if}
    </div>
    <div class="flex gap-2">
      <button onclick={() => load(epoch)} class="btn-ghost p-2" title="Refresh"><RefreshCw size={14} /></button>
      {#if canManage}
        <button onclick={() => fileInput?.click()} disabled={uploading} class="btn-primary text-xs px-3 py-1.5 flex items-center gap-1.5 disabled:opacity-40">
          <Upload size={13} /> {uploading ? `Uploading ${Math.round(uploadProgress * 100)}%` : 'Upload archive'}
        </button>
        <input type="file" class="hidden" accept=".zip,.pak,.dll" bind:this={fileInput} onchange={onPick} />
      {/if}
    </div>
  </div>

  {#if !canManage}
    <div class="card text-xs text-deep-400 flex items-center gap-2"><Info size={14} /> Read-only: you need MODS_MANAGE to change mods.</div>
  {/if}

  <div class="flex flex-wrap gap-1 border-b border-deep-600/30 pb-px" role="tablist">
    {#each tabs as t (t.id)}
      <button role="tab" aria-selected={tab === t.id} onclick={() => (tab = t.id)}
              class="text-xs px-4 py-2 uppercase tracking-wider font-semibold transition rounded-t flex items-center gap-1.5
                     {tab === t.id ? 'bg-deep-800/60 text-strong border-b-2 border-pal-500' : 'text-deep-400 hover:text-deep-200'}">
        {t.label} ({t.count})
      </button>
    {/each}
  </div>

  {#if loading}
    <div class="card h-40 flex items-center justify-center text-deep-400 text-xs"><Puzzle size={16} class="mr-2" /> Loading…</div>
  {:else if tab === 'script'}
    <div class="card">
      {#each ue4ss?.mods ?? [] as m (m.name)}
        <div class="flex items-center gap-3 p-2 border-b border-deep-700/20 last:border-0 text-xs">
          <span class="w-7 h-7 shrink-0 flex items-center justify-center rounded-sm {m.orphan ? 'bg-yellow-500/20 text-yellow-300' : m.enabled ? 'bg-teal-500/20 text-teal-300' : 'bg-deep-700/50 text-deep-400'}"><Puzzle size={13} /></span>
          <span class="min-w-0 flex-1">
            <span class="block font-medium text-strong truncate">{m.name}</span>
            <span class="text-[10px] {m.orphan ? 'text-yellow-300' : 'text-deep-400'}">
              {#if m.orphan}
                in mods.txt but no folder — remove it from mods.txt to clear this row
              {:else}
                {formatBytes(m.size_bytes)}{#if !m.listed} · not in mods.txt (disabled){:else if UE4SS_STOCK.includes(m.name)} · UE4SS stock mod{/if}{#if m.has_enabled_txt} · enabled.txt{/if}
              {/if}
            </span>
          </span>
          {#if canManage}
            <button onclick={() => toggle(m)} class="btn-ghost p-1.5 {m.enabled ? 'text-yellow-300' : 'text-teal-300'}"
                    title={m.enabled ? 'Disable (mods.txt : 0)' : 'Enable (mods.txt : 1)'}>
              {#if m.enabled}<Pause size={13} />{:else}<Play size={13} />{/if}
            </button>
            <button onclick={() => remove('script', m.name)} class="btn-ghost p-1.5 text-red-300" title="Delete mod folder"><Trash2 size={13} /></button>
          {/if}
        </div>
      {:else}
        <p class="text-deep-400 text-center py-6 text-xs">
          No UE4SS mods. Upload a mod zip (a folder with <code>scripts/main.lua</code> or a flat <code>scripts/</code> layout) — it lands in <code>Mods/</code>.
        </p>
      {/each}
    </div>
  {:else if tab === 'logic'}
    <div class="card">
      {#each logic as m (m.name)}
        <div class="flex items-center gap-3 p-2 border-b border-deep-700/20 last:border-0 text-xs">
          <span class="min-w-0 flex-1 font-medium text-strong truncate">{m.name}</span>
          <span class="text-[10px] text-deep-400">{formatBytes(m.size_bytes)}</span>
          {#if canManage}
            <button onclick={() => remove('logic', m.name)} class="btn-ghost p-1.5 text-red-300"><Trash2 size={13} /></button>
          {/if}
        </div>
      {:else}
        <p class="text-deep-400 text-center py-6 text-xs">
          No logic mods. UE4SS Blueprint mods (.pak) go to <code>Pal/Content/Paks/LogicMods</code>.
        </p>
      {/each}
    </div>
  {:else}
    <div class="card">
      {#if native.length === 0}
        <p class="text-deep-400 text-center py-6 text-xs">
          No native mods. Proxy-DLL mods (e.g. PalDefender) live directly in <code>Pal/Binaries/Win64/</code>, like on a bare-metal server;
          the server loads the known proxy names (d3d9, d3d11, dinput8, dxgi, winhttp, version, winmm, xinput1_3) on start.
        </p>
      {:else}
        {#each native as m (m.name)}
          <div class="flex items-center gap-3 p-2 border-b border-deep-700/20 last:border-0 text-xs">
            <span class="min-w-0 flex-1 font-medium text-strong truncate">{m.name}{m.is_dir ? '/' : ''}</span>
            <span class="text-[10px] text-deep-400">{m.is_dir ? 'folder' : formatBytes(m.size_bytes)}</span>
            {#if canManage}
              <button onclick={() => remove('native', m.name)} class="btn-ghost p-1.5 text-red-300"><Trash2 size={13} /></button>
            {/if}
          </div>
        {/each}
      {/if}
    </div>
  {/if}

  {#if running}
    <p class="text-[11px] text-yellow-300 flex items-center gap-1.5"><Info size={12} /> The server is running — restart to load mod changes.</p>
  {/if}
</div>
