<script lang="ts">
  /**
   * A toggle (role="switch"): the track and thumb, then an optional state
   * word. Bind with `bind:checked` or follow it through `onchange`.
   */
  let {
    checked = $bindable(false),
    disabled = false,
    name = '',
    text = '',
    class: className = '',
    onchange,
  }: {
    checked?: boolean;
    disabled?: boolean;
    name?: string;
    /** Visible state word after the switch. */
    text?: ((on: boolean) => string) | string;
    class?: string;
    onchange?: (checked: boolean) => void;
  } = $props();

  const label = $derived(typeof text === 'function' ? text(checked) : text);

  function toggle() {
    if (disabled) return;
    checked = !checked;
    onchange?.(checked);
  }
</script>

<button type="button" role="switch" aria-checked={checked} aria-label={name} {disabled} class="switch {className}" onclick={toggle}>
  <span class="switch-track"><span class="switch-thumb"></span></span>
  {#if label}<span class="text-xs {checked ? 'text-primary-300' : 'text-muted'}">{label}</span>{/if}
</button>
