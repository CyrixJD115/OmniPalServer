<script lang="ts">
  /**
   * One PalWorldSettings.ini setting: friendly name and description on the
   * left, the right control for its type on the right, plus a reset button
   * when the value differs from the game's default. Edits go to the page's
   * edit map through `onedit`; saving happens at page level.
   */
  import type { WorldSettingEntry } from '$types/index';
  import {
    effective, differsFromDefault, validate, parseNumberInput, parseIdList, describeValue,
  } from '$lib/worldsettings';
  import { RotateCcw, Lock, Zap, Eye, EyeOff } from '@lucide/svelte';

  let {
    entry, edits, canEdit, showKeys, onedit,
  }: {
    entry: WorldSettingEntry;
    edits: Record<string, unknown>;
    canEdit: boolean;
    showKeys: boolean;
    onedit: (key: string, value: unknown) => void;
  } = $props();

  const value = $derived(effective(entry, edits));
  const edited = $derived(entry.key in edits);
  const error = $derived(edited ? validate(entry, value) : null);
  const locked = $derived(!canEdit || entry.managed || entry.unknown);
  const resettable = $derived(!locked && differsFromDefault(entry, edits));
  let reveal = $state(false);

  const inputBase = 'input w-full text-xs py-1.5';
  const ring = $derived(error ? 'input-invalid' : edited ? 'input-edited' : '');

  function toggleChoice(c: string) {
    const list = Array.isArray(value) ? (value as string[]) : [];
    onedit(entry.key, list.includes(c) ? list.filter((x) => x !== c) : [...list, c]);
  }
</script>

<div class="grid grid-cols-1 sm:grid-cols-[minmax(0,1fr)_minmax(0,18rem)] gap-x-4 gap-y-2 p-3 well">
  <div class="min-w-0">
    <p class="text-sm text-surface-50 flex flex-wrap items-center gap-x-2 gap-y-0.5">
      <span class="font-semibold">{entry.unknown ? entry.key : entry.label}</span>
      {#if entry.perf}
        <span class="inline-flex items-center gap-0.5 text-[9px] uppercase tracking-wider text-warning-300"
              title="Raising this costs server performance (official docs)"><Zap size={10} /> perf</span>
      {/if}
      {#if entry.managed}
        <span class="inline-flex items-center gap-0.5 text-[9px] uppercase tracking-wider text-warning-300"
              title="The panel sets this at every start"><Lock size={10} /> managed</span>
      {/if}
      {#if edited}<span class="text-[9px] uppercase tracking-wider text-primary-300">unsaved</span>{/if}
    </p>
    <p class="text-[11px] text-muted leading-snug mt-0.5">{entry.description}</p>
    {#if showKeys && !entry.unknown}<p class="text-[10px] font-mono text-surface-500 mt-0.5 break-all">{entry.key}</p>{/if}
  </div>

  <div class="min-w-0 flex items-start gap-2">
    <div class="flex-1 min-w-0">
      {#if entry.unknown}
        <input class="{inputBase} font-mono" value={String(entry.value)} disabled aria-label={entry.key} />
      {:else if entry.kind === 'bool'}
        <button role="switch" aria-checked={value === true} aria-label={entry.label} disabled={locked}
                onclick={() => onedit(entry.key, !(value === true))}
                class="mt-1 flex items-center gap-2 disabled:opacity-50 disabled:cursor-not-allowed">
          <span class="relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors {value === true ? 'bg-primary-500' : 'bg-surface-600'} {edited ? 'ring-1 ring-primary-400/70' : ''}">
            <span class="inline-block h-4 w-4 rounded-full bg-white shadow transition-transform {value === true ? 'translate-x-4' : 'translate-x-0.5'}"></span>
          </span>
          <span class="text-xs {value === true ? 'text-success-300' : 'text-muted'}">{value === true ? 'On' : 'Off'}</span>
        </button>
      {:else if entry.kind === 'enum' && entry.choices}
        <select class="{inputBase} {ring}" value={String(value)} disabled={locked} aria-label={entry.label}
                onchange={(ev) => onedit(entry.key, (ev.currentTarget as HTMLSelectElement).value)}>
          {#if !entry.choices.includes(String(value))}<option value={String(value)}>{String(value)} (not a known option)</option>{/if}
          {#each entry.choices as c, i (c)}<option value={c}>{entry.choice_labels?.[i] ?? c}</option>{/each}
        </select>
      {:else if entry.kind === 'list' && entry.choices}
        <div class="flex flex-wrap gap-1.5" role="group" aria-label={entry.label}>
          {#each entry.choices as c (c)}
            {@const on = Array.isArray(value) && (value as string[]).includes(c)}
            <button type="button" disabled={locked} onclick={() => toggleChoice(c)} aria-pressed={on}
                    class="text-xs px-2.5 py-1.5 border transition disabled:opacity-50
                           {on ? 'border-primary-500/70 bg-primary-500/15 text-surface-50' : 'border-surface-600/50 text-muted'}">
              {c}
            </button>
          {/each}
        </div>
      {:else if entry.kind === 'list'}
        <input class="{inputBase} font-mono {ring}" value={Array.isArray(value) ? (value as string[]).join(', ') : ''}
               placeholder="none" disabled={locked} aria-label={entry.label}
               onchange={(ev) => onedit(entry.key, parseIdList((ev.currentTarget as HTMLInputElement).value))} />
      {:else if entry.kind === 'int' || entry.kind === 'float'}
        <div class="flex items-center gap-1.5">
          <input type="number" inputmode="decimal" class="{inputBase} font-mono {ring}"
                 value={value as number} step={entry.kind === 'int' ? 1 : 'any'}
                 min={entry.min ?? undefined} max={entry.max ?? undefined}
                 disabled={locked} aria-label={entry.label} aria-invalid={!!error}
                 oninput={(ev) => onedit(entry.key, parseNumberInput((ev.currentTarget as HTMLInputElement).value))} />
          {#if entry.unit}<span class="text-xs text-muted shrink-0 w-8">{entry.unit}</span>{/if}
        </div>
      {:else if entry.secret}
        <div class="flex items-center gap-1.5">
          <input type={reveal ? 'text' : 'password'} class="{inputBase} font-mono {ring}" value={String(value ?? '')}
                 autocomplete="off" disabled={locked} aria-label={entry.label} placeholder="none"
                 oninput={(ev) => onedit(entry.key, (ev.currentTarget as HTMLInputElement).value)} />
          <button type="button" class="btn btn-ghost btn-icon shrink-0" onclick={() => (reveal = !reveal)}
                  aria-label={reveal ? 'Hide' : 'Show'} title={reveal ? 'Hide' : 'Show'}>
            {#if reveal}<EyeOff size={13} />{:else}<Eye size={13} />{/if}
          </button>
        </div>
      {:else}
        <input class="{inputBase} {ring}" value={String(value ?? '')} disabled={locked} aria-label={entry.label}
               placeholder="blank"
               oninput={(ev) => onedit(entry.key, (ev.currentTarget as HTMLInputElement).value)} />
      {/if}
      {#if error}<p class="text-[10px] text-error-400 mt-1">{error}</p>{/if}
    </div>
    <div class="w-7 shrink-0">
      {#if resettable}
        <button type="button" class="btn btn-ghost btn-icon text-surface-300 hover:text-surface-50"
                onclick={() => onedit(entry.key, entry.default_value)}
                title="Reset to default ({describeValue(entry, entry.default_value)})"
                aria-label="Reset {entry.label} to default">
          <RotateCcw size={13} />
        </button>
      {/if}
    </div>
  </div>
</div>
