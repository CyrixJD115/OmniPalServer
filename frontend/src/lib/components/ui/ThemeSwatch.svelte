<script lang="ts">
  /**
   * A palette preview: three cells read straight from the palette files by
   * re-scoping `data-theme` on the swatch, so it can never drift from what
   * the theme paints. The custom theme paints its own accent on the default
   * palette.
   */
  import type { ThemeId } from '$lib/theme';

  let { id, accent = '' }: { id: ThemeId; accent?: string } = $props();
</script>

<span class="theme-swatch" data-theme={id === 'custom' ? 'dark' : id} aria-hidden="true">
  <i style="background: var(--color-surface-950)"></i>
  <i style={id === 'custom' ? `background: ${accent}` : 'background: var(--color-primary-500)'}></i>
  <i style="background: var(--color-surface-700)"></i>
</span>
