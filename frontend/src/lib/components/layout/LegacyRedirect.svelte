<script lang="ts">
  /**
   * A page that has become a tab of another one. Its path lives on so that
   * bookmarks, old links and muscle memory land in the right place; a hash
   * from before the page had routes (`/settings#server`) maps too, and so
   * does the tab the old page named (`/world?tab=performance`).
   */
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';

  let {
    to,
    hashes = {},
    tabs = {},
    keep = [],
  }: {
    to: string;
    hashes?: Record<string, string>;
    /** Where a `?tab=` of the old page leads now, by tab id. */
    tabs?: Record<string, string>;
    /** Query parameters of the old address that follow into the new one. */
    keep?: string[];
  } = $props();

  onMount(() => {
    const params = new URLSearchParams(location.search);
    const next = new URL(hashes[location.hash.slice(1)] ?? tabs[params.get('tab') ?? ''] ?? to, location.origin);
    for (const key of keep) {
      const value = params.get(key);
      if (value) next.searchParams.set(key, value);
    }
    goto(next.pathname + next.search + next.hash, { replaceState: true, keepFocus: true });
  });
</script>
