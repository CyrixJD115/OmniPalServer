/**
 * Tabs that live in the URL. A page's tabs are `?tab=<id>` (and a second row
 * `?tab=mods&kind=logic`, and so on), so every tab can be linked to, reloaded
 * and reached with the back button. The first tab is the bare page: it has no
 * parameter, so `/console` and `/console?tab=console` are the same place.
 *
 * A tab is an ordinary link to the page it is on. Switching is a client-side
 * navigation there: the page component stays mounted (so what it holds on to
 * keeps its state), and `page.url` — which a page reads to decide what to
 * show — always matches the address bar. Shallow routing would not do:
 * `pushState` changes the address, but `page.url` keeps describing the page as
 * it was navigated to, so the tab row would not follow a click.
 */
import { goto } from '$app/navigation';
import { page } from '$app/stores';
import { get } from 'svelte/store';

/** The tab a URL names, or `null` when it names none (the first tab). */
export function urlTab(url: URL, param = 'tab'): string | null {
  const id = url.searchParams.get(param);
  return id ? id : null;
}

/** The tab to show: the one the URL names when the page has it, else the first. */
export function tabId<Id extends string>(url: URL, tabs: ReadonlyArray<{ id: Id }>, param = 'tab'): Id {
  const wanted = urlTab(url, param);
  return (tabs.find((t) => t.id === wanted) ?? tabs[0]).id;
}

/** The address of a tab of the page at `url`. `null` is the first tab (the bare page). */
export function tabUrl(url: URL, param: string, id: string | null): URL {
  const next = new URL(url);
  if (id) next.searchParams.set(param, id);
  else next.searchParams.delete(param);
  // A hash only ever came from a pre-routes link; it does not follow into a tab.
  next.hash = '';
  return next;
}

/** `tabUrl` as a link target. */
export function tabHref(url: URL, param: string, id: string | null): string {
  const next = tabUrl(url, param, id);
  return next.pathname + next.search;
}

/**
 * Leave a parameter the page no longer has a tab for (e.g. a tab the
 * permission to see was withdrawn): the address loses it, and the current
 * history entry is rewritten rather than added to.
 */
export async function dropTab(param: string): Promise<void> {
  await goto(tabHref(get(page).url, param, null), { replaceState: true, keepFocus: true, noScroll: true });
}
