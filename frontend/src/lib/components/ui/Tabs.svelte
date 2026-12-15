<script lang="ts" generics="Id extends string">
  /**
   * One row of tabs, in PalStudio's section-tab style. Tabs wrap rather than
   * scroll: a tab off the edge looks like it does not exist. Every tab is part
   * of the address, so it can be linked to, reloaded and reached with the
   * back button.
   *
   * Query tabs:  `<Tabs tabs={[{ id, label }]} param="tab" />` — the active
   * tab is `?tab=<id>` (the first tab: no parameter). The page reads the same
   * parameter to decide what to show (`tabId(page.url, tabs)` from
   * `$lib/urlTabs`).
   * Sub-routes:  `<Tabs tabs={[{ id, label, href: '/x/y' }]} />` — the active
   * tab is the one whose route is open.
   */
  import { page } from '$app/state';
  import { tabId, tabHref, dropTab, urlTab } from '$lib/urlTabs';
  import type { TabItem } from './types';

  let {
    tabs,
    param = 'tab',
    label,
    class: className = '',
  }: { tabs: TabItem<Id>[]; param?: string; label: string; class?: string } = $props();

  let buttons: (HTMLAnchorElement | null)[] = $state([]);

  const routed = $derived(tabs.some((t) => t.href));
  const active = $derived(routed ? null : tabId(page.url, tabs, param));

  function isActive(tab: TabItem<Id>): boolean {
    if (!tab.href) return tab.id === active;
    // Exact: a section's own page (`/paldefender`) is not also the active
    // tab while one of its sub-pages (`/paldefender/logs`) is open.
    const path = page.url.pathname.replace(/\/+$/, '') || '/';
    return path === tab.href.replace(/\/+$/, '');
  }

  function hrefOf(tab: TabItem<Id>, index: number): string {
    return tab.href ?? tabHref(page.url, param, index === 0 ? null : tab.id);
  }

  // A URL naming a tab this row does not have falls back to the first, and
  // the address bar follows.
  $effect(() => {
    if (routed) return;
    const wanted = urlTab(page.url, param);
    if (wanted && !tabs.some((t) => t.id === wanted)) void dropTab(param);
  });

  /** The element the page scrolls in: the nearest ancestor that scrolls.
   *  The router only manages the window's scroll, and this page scrolls in
   *  its main area, so a tab starts at the top from here. */
  function scroller(el: Element): HTMLElement | null {
    for (let node = el.parentElement; node; node = node.parentElement) {
      const { overflowY } = getComputedStyle(node);
      if (overflowY === 'auto' || overflowY === 'scroll') return node as HTMLElement;
    }
    return null;
  }

  /** A normal click follows the link (the router makes it client-side) and
   *  starts the tab at the top. A click with a modifier key opens the tab
   *  somewhere else, which the browser handles on its own. */
  function onclick(event: MouseEvent) {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
    scroller(event.currentTarget as Element)?.scrollTo(0, 0);
  }

  function onKeydown(event: KeyboardEvent, index: number) {
    let next = index;
    if (event.key === 'ArrowRight') next = (index + 1) % tabs.length;
    else if (event.key === 'ArrowLeft') next = (index - 1 + tabs.length) % tabs.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = tabs.length - 1;
    else return;
    event.preventDefault();
    buttons[next]?.click();
    buttons[next]?.focus();
  }
</script>

<!-- keep the focus on the tab that was activated; the window does not scroll here -->
<div class="border-surface-700/40 bg-surface-900/40 flex shrink-0 flex-wrap border-b {className}" role="tablist" aria-label={label} data-sveltekit-keepfocus data-sveltekit-noscroll>
  {#each tabs as tab, index (tab.id)}
    {@const selected = isActive(tab)}
    <a
      bind:this={buttons[index]}
      href={hrefOf(tab, index)}
      role="tab"
      aria-selected={selected}
      tabindex={selected ? 0 : -1}
      class="h-11 min-w-fit flex-1 items-center justify-center gap-2 px-3 text-sm whitespace-nowrap transition-colors flex
             {selected ? 'text-primary-300 border-primary-400 font-bold border-b-2' : 'text-surface-300 hover:bg-surface-800/50 hover:text-surface-50'}"
      onclick={onclick}
      onkeydown={(e) => onKeydown(e, index)}
    >
      {#if tab.icon}<tab.icon size={16} class="shrink-0" />{/if}
      <span>{tab.label}</span>
      {#if tab.count != null}<span class="font-normal opacity-70">({tab.count})</span>{/if}
    </a>
  {/each}
</div>
