<script lang="ts">
  /**
   * The palette picker that hangs off the sidebar footer: every palette with
   * its swatch, plus the custom accent. The panel is positioned FIXED at the
   * trigger's screen position — the rail is narrow (4rem collapsed) and its
   * backdrop blur would otherwise clip or re-anchor an absolutely positioned
   * menu. Clicking outside or Escape closes it.
   */
  import { onMount } from 'svelte';
  import { Palette, Check } from '@lucide/svelte';
  import { THEMES, theme, customAccent } from '$lib/theme';
  import ThemeSwatch from './ThemeSwatch.svelte';

  let { label = '' }: { label?: string } = $props();

  const WIDTH = 240; // w-60
  let open = $state(false);
  let root = $state<HTMLElement | null>(null);
  /** Viewport-relative spot for the fixed panel. */
  let at = $state({ left: 12, bottom: 12 });

  function toggle() {
    if (open || !root) {
      open = !open;
      return;
    }
    const r = root.getBoundingClientRect();
    const vw = window.innerWidth;
    at = {
      left: Math.max(8, Math.min(r.left, vw - WIDTH - 8)),
      bottom: window.innerHeight - r.top + 8,
    };
    open = true;
  }

  function onOutside(e: MouseEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') open = false;
  }
  onMount(() => {
    document.addEventListener('click', onOutside);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('click', onOutside);
      document.removeEventListener('keydown', onKey);
    };
  });
</script>

<div bind:this={root} class="relative">
  <button type="button" class="nav-link nav-link-inactive w-full" aria-haspopup="listbox" aria-expanded={open}
          title="Theme" onclick={toggle}>
    <Palette size={16} class="shrink-0" />
    {#if label}<span class="truncate">{label}</span>{/if}
  </button>

  {#if open}
    <div class="card fixed z-50 max-h-[60vh] overflow-y-auto p-2!" role="listbox" aria-label="Theme"
         style="left: {at.left}px; bottom: {at.bottom}px; width: {WIDTH}px">
      {#each THEMES as t (t.id)}
        {@const active = $theme === t.id}
        <button type="button" role="option" aria-selected={active} class="section-nav-link" onclick={() => { theme.set(t.id); open = false; }}>
          <ThemeSwatch id={t.id} accent={$customAccent} />
          <span class="min-w-0 flex-1 truncate">{t.label}</span>
          {#if active}<Check size={14} class="text-primary-300 shrink-0" />{/if}
        </button>
      {/each}
      <p class="text-muted mt-1 px-3 text-xs">More in Settings › Appearance</p>
    </div>
  {/if}
</div>
