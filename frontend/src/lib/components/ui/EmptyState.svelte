<script lang="ts">
  /** A centered "nothing here" block: icon, title and one or two lines. */
  import type { Snippet } from 'svelte';
  import type { LucideIcon } from './types';

  let { icon: Icon, title, compact = false, children }: { icon: LucideIcon; title: string; compact?: boolean; children?: Snippet } = $props();
</script>

<div class="card text-center {compact ? 'py-6' : 'py-12'}">
  <Icon size={compact ? 22 : 30} class="text-muted mx-auto mb-3 opacity-60" />
  <p class="text-surface-50 text-sm font-semibold">{title}</p>
  {#if children}
    <div class="text-muted mx-auto mt-1 max-w-xl text-xs leading-relaxed">
      {@render children()}
    </div>
  {/if}
</div>
