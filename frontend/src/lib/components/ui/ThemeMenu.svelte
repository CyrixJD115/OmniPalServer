<script lang="ts">
  /**
   * The palette picker that hangs off the sidebar footer: every palette with
   * its swatch, plus the custom accent. Clicking outside or Escape closes it.
   */
  import { onMount } from 'svelte';
  import { Palette, Check } from '@lucide/svelte';
  import { THEMES, theme, customAccent } from '$lib/theme';
  import ThemeSwatch from './ThemeSwatch.svelte';

  let { label = '' }: { label?: string } = $props();

  let open = $state(false);
  let root = $state<HTMLElement | null>(null);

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
          title="Theme" onclick={() => (open = !open)}>
    <Palette size={16} class="shrink-0" />
    {#if label}<span class="truncate">{label}</span>{/if}
  </button>

  {#if open}
    <div class="card absolute bottom-full left-0 z-40 mb-2 w-60 p-2!" role="listbox" aria-label="Theme">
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
