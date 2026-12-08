<script lang="ts">
  /** Pretty-printed JSON, bounded so a large document never floods a card. */
  let { value, limit = 24000 }: { value: unknown; limit?: number } = $props();

  const text = $derived.by(() => {
    let out: string;
    try {
      out = JSON.stringify(value, null, 2) ?? String(value);
    } catch {
      out = String(value);
    }
    return out.length > limit ? `${out.slice(0, limit)}\n… truncated` : out;
  });
</script>

<pre class="font-mono text-[11px] leading-5 text-deep-200 whitespace-pre-wrap break-all max-h-96 overflow-auto p-3 border border-deep-600/40 bg-black/40">{text}</pre>
