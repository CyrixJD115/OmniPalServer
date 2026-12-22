<script lang="ts">
  /**
   * Page title row: the gradient heading, an optional subtitle and meta line
   * under it, and the page's primary actions on the right.
   */
  import type { Snippet } from 'svelte';

  let {
    title,
    subtitle = '',
    meta,
    actions,
  }: { title: string; subtitle?: string; meta?: Snippet; actions?: Snippet } = $props();
</script>

<div class="flex flex-wrap items-start justify-between gap-x-4 gap-y-3">
  <div class="min-w-0">
    <h1 class="heading-gradient text-xl leading-tight font-bold">{title}</h1>
    {#if subtitle}
      <p class="text-muted mt-1 text-xs">{subtitle}</p>
    {/if}
    {@render meta?.()}
  </div>
  {#if actions}
    <div class="flex min-w-0 max-w-full flex-wrap items-center gap-2">
      {@render actions()}
    </div>
  {/if}
</div>
