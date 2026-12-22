import { onMount } from 'svelte';

// A single prompt covers all editors on the current page. Check at navigation
// time so a just-saved draft or a same-instance refresh never trips the guard.
const drafts = new Set<() => boolean>();

export function trackDraft(dirty: () => boolean) {
  onMount(() => {
    drafts.add(dirty);
    return () => { drafts.delete(dirty); };
  });
}

export function hasDraft() {
  return [...drafts].some(dirty => dirty());
}

export function confirmDiscardDrafts() {
  return !hasDraft() || window.confirm('Discard unsaved changes?');
}
