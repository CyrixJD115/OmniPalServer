<script lang="ts">
  /**
   * One figure in a summary row: a caption, the figure, optional extra
   * content (a meter, a status line) and a line of detail. Links to its page
   * when `href` is given.
   */
  import type { Snippet } from 'svelte';
  import type { LucideIcon } from './types';

  let {
    label,
    value = undefined,
    hint = '',
    icon,
    tone = 'text-primary-400',
    href = '',
    mono = true,
    valueClass = '',
    children,
  }: {
    label: string;
    value?: string | number | null;
    hint?: string;
    icon?: LucideIcon;
    /** Text colour of the icon, e.g. `text-success-400`. */
    tone?: string;
    href?: string;
    mono?: boolean;
    /** Extra classes for the figure (e.g. `text-sm` for text values). */
    valueClass?: string;
    children?: Snippet;
  } = $props();

  const tag = $derived(href ? 'a' : 'div');
  // Capitalized so it can stand in as the dynamic element below.
  const Glyph = $derived(icon);
</script>

<svelte:element
  this={tag}
  {href}
  class="bg-surface-900/60 border-surface-700/40 flex min-w-0 flex-col gap-1.5 rounded border p-3.5 transition-all duration-150
         {href ? 'hover:border-primary-500/50 card-hover' : ''}"
>
  <div class="flex items-center justify-between gap-2">
    <span class="text-muted text-xs font-semibold tracking-wider uppercase">{label}</span>
    {#if Glyph}
      <Glyph size={15} class={tone} />
    {/if}
  </div>
  {#if value != null}
    <p class="truncate font-bold text-surface-50 {mono ? 'font-mono text-xl' : 'text-lg'} {valueClass}" title={String(value)}>{value}</p>
  {/if}
  {@render children?.()}
  {#if hint}<p class="text-muted truncate text-xs" title={hint}>{hint}</p>{/if}
</svelte:element>
