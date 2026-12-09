<script lang="ts">
  /**
   * A tinted, left-ruled note. `tone` picks the colour; `icon` (default on)
   * adds the matching glyph.
   */
  import { Info, CheckCircle2, TriangleAlert, XCircle } from '@lucide/svelte';
  import type { LucideIcon } from './types';

  let { tone = 'info', icon = true, children }: { tone?: 'info' | 'success' | 'warning' | 'danger'; icon?: boolean; children?: import('svelte').Snippet } = $props();

  const GLYPH: Record<string, LucideIcon> = { info: Info, success: CheckCircle2, warning: TriangleAlert, danger: XCircle };
  const Glyph = $derived(GLYPH[tone] ?? Info);
</script>

<div class="callout callout-{tone}" role={tone === 'danger' || tone === 'warning' ? 'alert' : 'note'}>
  {#if icon}
    <Glyph size={16} />
  {/if}
  <div class="min-w-0 flex-1">
    {@render children?.()}
  </div>
</div>
