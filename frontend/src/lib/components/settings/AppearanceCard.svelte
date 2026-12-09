<script lang="ts">
  /**
   * Palette, custom accent, density and size — all per browser. A palette is
   * one `data-theme` value; the custom theme keeps the default palette and
   * re-derives its primary ramp from the accent color.
   */
  import { Palette, Check, Ruler } from '@lucide/svelte';
  import { THEMES, theme, customAccent, uiDensity, uiFontScale, isHexColor } from '$lib/theme';
  import ThemeSwatch from '$components/ui/ThemeSwatch.svelte';

  // The color input emits #rrggbb live while dragging; seeded from the saved accent.
  let customHexInput = $state($customAccent);
  function applyCustomAccent(hex: string) {
    customHexInput = hex;
    if (!isHexColor(hex)) return;
    customAccent.set(hex.toLowerCase());
    theme.set('custom');
  }
  const customActive = $derived($theme === 'custom');
</script>

<div class="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,22rem)]">
  <div class="card min-w-0">
    <h2 class="card-header"><Palette size={14} /> Palette</h2>
    <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
      {#each THEMES as t (t.id)}
        {@const active = $theme === t.id}
        <button type="button" onclick={() => theme.set(t.id)} aria-pressed={active}
                class="border-surface-600/50 bg-surface-900/40 hover:border-primary-500/50 flex items-center gap-3 rounded border-2 p-3 text-left transition-all duration-150
                       {active ? 'border-primary-400 bg-primary-500/10 shadow-glow-paldium-sm' : ''}">
          <ThemeSwatch id={t.id} accent={$customAccent} />
          <span class="min-w-0 flex-1">
            <span class="block truncate text-sm font-bold {active ? 'text-primary-200' : 'text-surface-50'}">{t.label}</span>
            <span class="text-muted block truncate text-xs">{t.hint}</span>
          </span>
          {#if active}<Check size={16} class="text-primary-300 shrink-0" />{/if}
        </button>
      {/each}
    </div>

    <!-- Custom accent -->
    <div class="border-surface-700/50 mt-5 flex flex-wrap items-center gap-3 border-t pt-4">
      <input type="color" value={customHexInput}
             oninput={(e) => applyCustomAccent((e.currentTarget as HTMLInputElement).value)}
             class="border-surface-600 bg-surface-900 h-9 w-12 cursor-pointer rounded border p-0.5"
             aria-label="Pick a custom accent color" />
      <input class="input w-32 font-mono" value={customHexInput} spellcheck="false"
             onchange={(e) => applyCustomAccent((e.currentTarget as HTMLInputElement).value.trim())}
             placeholder="#2b87f5" aria-label="Custom accent hex" />
      <button type="button" onclick={() => applyCustomAccent(customHexInput)} aria-pressed={customActive} class="btn btn-primary btn-sm">
        Use color
      </button>
      <p class="hint basis-full">
        The custom theme paints this accent over the Dark palette: buttons, highlights and glows all follow it.
      </p>
    </div>
  </div>

  <div class="space-y-4">
    <div class="card">
      <h2 class="card-header"><Ruler size={14} /> Density</h2>
      <div class="segmented" role="group" aria-label="UI density">
        <button type="button" onclick={() => uiDensity.set('comfortable')} aria-pressed={$uiDensity === 'comfortable'}>Comfortable</button>
        <button type="button" onclick={() => uiDensity.set('compact')} aria-pressed={$uiDensity === 'compact'}>Compact</button>
      </div>
      <p class="hint mt-3">Compact tightens the padding of cards and buttons.</p>
    </div>

    <div class="card">
      <h2 class="card-header">Interface size</h2>
      <div class="flex items-center gap-3">
        <input type="range" min="90" max="120" step="5" value={Math.round($uiFontScale * 100)} class="w-full"
               oninput={(e) => uiFontScale.set(Number((e.currentTarget as HTMLInputElement).value) / 100)}
               aria-label="Interface size" />
        <span class="text-surface-200 w-12 text-right font-mono text-sm">{Math.round($uiFontScale * 100)}%</span>
      </div>
      <div class="mt-3 flex items-center justify-between gap-2">
        <p class="hint">Scales every panel surface; combines with density.</p>
        <button type="button" onclick={() => uiFontScale.set(1)} class="btn btn-ghost btn-sm" title="Reset to 100%">Reset</button>
      </div>
    </div>
  </div>
</div>
