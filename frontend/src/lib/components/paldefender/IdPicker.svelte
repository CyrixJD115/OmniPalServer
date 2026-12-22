<script lang="ts">
  import { api } from '$lib/api/client';
  import { pd, type Suggestion } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { Search } from '@lucide/svelte';

  let { kind, label, value = $bindable(''), disabled = false }: {
    kind: string; label: string; value?: string; disabled?: boolean;
  } = $props();

  const uid = $props.id();
  const player = $derived(kind === 'player' || kind === 'target');
  const hasPlayers = $derived($activePermissions.includes('PLAYERS_VIEW'));
  const local = $derived(player || kind === 'template' || kind === 'summon');
  const hint = $derived(player
    ? hasPlayers ? 'Name or platform ID' : 'Platform ID'
    : kind === 'location' ? 'Travel point or ID' : 'Name or ID');
  let focus = $state(false);
  let loading = $state(false);
  let problem = $state('');
  let options = $state.raw<Suggestion[]>([]);
  let selected = $state(-1);

  async function list(kind: string, term: string, player: boolean, allowed: boolean) {
    if (player) {
      if (!allowed) return [];
      // Reconcile the game roster first. Keep saved players available even
      // when the game REST endpoint is offline.
      const online = await api.listPlayers().catch(() => null);
      const targets = new Map<string, Suggestion>();
      for (const p of online?.players ?? []) {
        if (!p.loading && p.user_id && p.user_id !== 'None') {
          targets.set(p.user_id, { id: p.user_id, name: `${p.name} · online${p.level ? ' · Lv ' + p.level : ''}` });
        }
      }
      const saved = await api.knownPlayers().catch(() => null);
      for (const p of saved?.players ?? []) {
        if (p.user_id && p.user_id !== 'None' && !targets.has(p.user_id)) {
          targets.set(p.user_id, { id: p.user_id, name: `${p.name} · saved` });
        }
      }
      if (!saved && !online?.rest_ok) throw new Error('Player list unavailable');
      return [...targets.values()];
    }
    if (kind === 'template' || kind === 'summon') {
      return (await pd.pals(kind)).files.filter(f => !f.example).map(f => ({ name: f.name, id: f.name }));
    }
    return (await pd.search(kind, term)).results;
  }

  $effect(() => {
    options = [];
    problem = '';
    if (!focus) return;
    const term = local ? '' : value.trim();
    const key = kind, isPlayer = player, allowed = hasPlayers;
    loading = true;
    let active = true;
    const timer = setTimeout(async () => {
      try {
        const results = await list(key, term, isPlayer, allowed);
        if (active) options = results;
      } catch {
        if (active) problem = 'Lookup unavailable. Enter the ID manually.';
      } finally {
        if (active) loading = false;
      }
    }, local ? 0 : 140);
    return () => { active = false; clearTimeout(timer); };
  });

  const matches = $derived(local
    ? options.filter(row => `${row.name} ${row.id}`.toLowerCase().includes(value.trim().toLowerCase())).slice(0, 16)
    : options);
  const open = $derived(focus && (!player || hasPlayers));
  function choose(row: Suggestion) {
    value = row.id;
    focus = false;
    selected = -1;
  }
  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === 'Escape') { focus = false; selected = -1; return; }
    if (event.key === 'Enter' && open && matches[selected]) {
      event.preventDefault();
      choose(matches[selected]);
    }
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      focus = true;
      if (!matches.length) return;
      selected = event.key === 'ArrowDown' ? (selected + 1) % matches.length
        : selected <= 0 ? matches.length - 1 : selected - 1;
      requestAnimationFrame(() => document.getElementById(`${uid}-${selected}`)?.scrollIntoView({ block: 'nearest' }));
    }
  }
</script>

<div class="relative">
  <Search size={13} class="pointer-events-none text-muted absolute top-1/2 left-2.5 -translate-y-1/2" />
  <input class="input w-full pl-8 font-mono" autocomplete="off" spellcheck="false" {disabled}
         bind:value placeholder={hint} aria-label={label} role="combobox" aria-autocomplete="list"
         aria-expanded={open} aria-controls={uid} aria-activedescendant={open && selected >= 0 ? `${uid}-${selected}` : undefined}
         onfocus={() => focus = true} onclick={() => focus = true} onblur={() => { focus = false; selected = -1; }}
         oninput={() => { focus = true; selected = -1; }} onkeydown={keydown} />
  {#if open}
    <div id={uid} role="listbox" aria-label={label}
         class="absolute top-full left-0 z-30 mt-1 max-h-56 w-full min-w-48 overflow-y-auto overscroll-contain rounded border border-surface-600 bg-surface-900 p-1 shadow-lg">
      {#each matches as row, i (i)}
        <button type="button" role="option" id="{uid}-{i}" tabindex="-1" aria-selected={selected === i}
                class="block w-full cursor-pointer rounded px-2 py-1.5 text-left text-sm break-words hover:bg-surface-700 {selected === i ? 'bg-surface-700' : ''}"
                onmousedown={(e) => e.preventDefault()} onclick={() => choose(row)}>
          <span class="text-surface-50">{row.name}</span>
          {#if row.x != null}<span class="text-muted text-xs"> · {row.x}, {row.y}</span>{/if}
          {#if row.name !== row.id}<span class="block break-all font-mono text-xs text-primary-300">{row.id}</span>{/if}
        </button>
      {:else}
        <p class="hint p-2">{loading ? 'Looking up…' : problem || 'No matches. You can enter an ID.'}</p>
      {/each}
    </div>
  {/if}
</div>
