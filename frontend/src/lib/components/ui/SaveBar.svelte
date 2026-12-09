<script lang="ts">
  /**
   * The sticky "N unsaved changes" bar above a form: what is pending, how
   * many of it is invalid, and Discard / Save.
   */
  import { Save, Undo2, Loader2 } from '@lucide/svelte';

  let {
    count,
    invalid = 0,
    saving = false,
    saveLabel = 'Save all',
    onsave,
    ondiscard,
  }: {
    count: number;
    invalid?: number;
    saving?: boolean;
    saveLabel?: string;
    onsave: () => void;
    ondiscard?: () => void;
  } = $props();
</script>

{#if count > 0}
  <div class="border-primary-500/50 bg-surface-900/95 sticky top-0 z-10 flex flex-wrap items-center gap-3 rounded border px-4 py-2.5 shadow-block backdrop-blur">
    <span class="text-surface-50 text-sm">
      {count} unsaved change{count === 1 ? '' : 's'}
    </span>
    {#if invalid}<span class="text-error-400 text-sm">· {invalid} invalid</span>{/if}
    <span class="flex-1"></span>
    {#if ondiscard}
      <button type="button" onclick={ondiscard} disabled={saving} class="btn btn-ghost btn-sm gap-1.5">
        <Undo2 size={13} /> Discard
      </button>
    {/if}
    <button type="button" onclick={onsave} disabled={saving || invalid > 0} class="btn btn-primary btn-sm gap-1.5">
      {#if saving}<Loader2 size={13} class="animate-spin" />{:else}<Save size={13} />{/if}
      {saveLabel}
    </button>
  </div>
{/if}
