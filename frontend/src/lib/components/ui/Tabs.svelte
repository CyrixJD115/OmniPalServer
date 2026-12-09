<script lang="ts" generics="Id extends string">
  /**
   * One row of tabs, in PalStudio's section-tab style. Tabs wrap rather than
   * scroll: a tab off the edge looks like it does not exist.
   *
   * Local state:  `<Tabs tabs={...} bind:value={tab} />`
   * Sub-routes:   `<Tabs tabs={[{ id, label, href: '/x/y' }]} />` — the active
   * tab follows the URL, so tabs are linkable and survive a reload.
   */
  import { page } from '$app/stores';
  import type { TabItem } from './types';

  let {
    tabs,
    value = $bindable('' as Id),
    label,
    class: className = '',
  }: { tabs: TabItem<Id>[]; value?: Id; label: string; class?: string } = $props();

  let buttons: (HTMLButtonElement | HTMLAnchorElement | null)[] = $state([]);

  function isActive(tab: TabItem<Id>): boolean {
    if (!tab.href) return tab.id === value;
    // Exact: a section's own page (`/paldefender`) is not also the active
    // tab while one of its sub-pages (`/paldefender/logs`) is open.
    const path = $page.url.pathname.replace(/\/+$/, '') || '/';
    return path === tab.href.replace(/\/+$/, '');
  }

  function select(tab: TabItem<Id>) {
    if (!tab.href) value = tab.id;
  }

  function onKeydown(event: KeyboardEvent, index: number) {
    const at = tabs.findIndex((t) => isActive(t));
    if (at === -1) return;
    let next = at;
    if (event.key === 'ArrowRight') next = (at + 1) % tabs.length;
    else if (event.key === 'ArrowLeft') next = (at - 1 + tabs.length) % tabs.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = tabs.length - 1;
    else return;
    event.preventDefault();
    select(tabs[next]);
    buttons[next]?.focus();
  }
</script>

<div class="border-surface-700/40 bg-surface-900/40 flex shrink-0 flex-wrap border-b {className}" role="tablist" aria-label={label}>
  {#each tabs as tab, index (tab.id)}
    {@const selected = isActive(tab)}
    {#if tab.href}
      <a
        bind:this={buttons[index]}
        href={tab.href}
        role="tab"
        aria-selected={selected}
        tabindex={selected ? 0 : -1}
        class="h-11 min-w-fit flex-1 items-center justify-center gap-2 px-3 text-sm whitespace-nowrap transition-colors flex
               {selected ? 'text-primary-300 border-primary-400 font-bold border-b-2' : 'text-surface-300 hover:bg-surface-800/50 hover:text-surface-50'}"
        onkeydown={(e) => onKeydown(e, index)}
      >
        {#if tab.icon}<tab.icon size={16} class="shrink-0" />{/if}
        <span>{tab.label}</span>
        {#if tab.count != null}<span class="font-normal opacity-70">({tab.count})</span>{/if}
      </a>
    {:else}
      <button
        bind:this={buttons[index]}
        type="button"
        role="tab"
        aria-selected={selected}
        tabindex={selected ? 0 : -1}
        class="h-11 min-w-fit flex-1 cursor-pointer items-center justify-center gap-2 px-3 text-sm whitespace-nowrap transition-colors flex
               {selected ? 'text-primary-300 border-primary-400 font-bold border-b-2' : 'text-surface-300 hover:bg-surface-800/50 hover:text-surface-50'}"
        onclick={() => select(tab)}
        onkeydown={(e) => onKeydown(e, index)}
      >
        {#if tab.icon}<tab.icon size={16} class="shrink-0" />{/if}
        <span>{tab.label}</span>
        {#if tab.count != null}<span class="font-normal opacity-70">({tab.count})</span>{/if}
      </button>
    {/if}
  {/each}
</div>
