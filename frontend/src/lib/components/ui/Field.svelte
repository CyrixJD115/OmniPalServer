<script lang="ts">
  /**
   * A labelled control: the caption above, the control, and an optional line
   * of help under it. The caption is the control's <label>, so clicking it
   * focuses the control — pass `group` for content that is not a single
   * form control (a button group, a row of inputs).
   */
  import type { Snippet } from 'svelte';

  let { label, hint = '', optional = false, group = false, class: className = '', children }: {
    label: string;
    hint?: string;
    optional?: boolean;
    group?: boolean;
    class?: string;
    children: Snippet;
  } = $props();

  const tag = $derived(group ? 'div' : 'label');
</script>

<div class="min-w-0 {className}">
  <svelte:element this={tag} class="block">
    <span class="form-label">
      {label}
      {#if optional}<span class="form-label-optional">optional</span>{/if}
    </span>
    {@render children()}
  </svelte:element>
  {#if hint}<p class="hint mt-1.5">{hint}</p>{/if}
</div>
