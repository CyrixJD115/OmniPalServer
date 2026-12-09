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

<pre class="code-pane max-h-96">{text}</pre>
