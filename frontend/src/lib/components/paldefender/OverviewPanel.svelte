<script lang="ts">
  /**
   * What is installed, whether the game will load it, how to reach it, and
   * where each tab of the page lives.
   */
  import { PD_LOG_DIRS, type PdOverview } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { Users, Gavel, MessageSquare, MessageSquareText, PlugZap, TerminalSquare, Puzzle, Settings2, ScrollText, ArrowRight } from '@lucide/svelte';
  import type { LucideIcon } from '$components/ui/types';
  import StatTile from '$components/ui/StatTile.svelte';
  import Callout from '$components/ui/Callout.svelte';
  import RestTestCard from './RestTestCard.svelte';

  let { overview }: { overview: PdOverview } = $props();

  const facts = $derived<[string, string, boolean, string][]>([
    ['PalDefender.dll', overview.installed ? 'present' : 'missing', overview.installed, ''],
    ['Proxy DLL', overview.proxy_dll ? `${overview.proxy_dll}.dll` : 'missing', overview.loadable, ''],
    ['REST API', overview.rest.enabled ? `on · port ${overview.rest.port}` : `off · port ${overview.rest.port}`, overview.rest.enabled, ''],
    ['REST tokens', String(overview.rest.tokens), overview.rest.tokens > 0, ''],
    ['Pal files', `${overview.pals.templates} · ${overview.pals.summons} · ${overview.pals.rules}`, true, 'templates · summons · rules'],
    ['Log folders', [overview.logs.main && 'main', overview.logs.restapi && 'REST API'].filter(Boolean).join(' · ') || 'none yet', overview.logs.main, ''],
  ]);

  // The tabs of this page, each with its own URL.
  const AREAS: { href: string; label: string; text: string; icon: LucideIcon; perm: string }[] = [
    { href: '/paldefender?tab=players', label: 'Players', text: 'Everyone the mod knows, online or saved, with guild and position', icon: Users, perm: 'PLAYERS_VIEW' },
    { href: '/paldefender?tab=moderation', label: 'Moderation', text: 'Kick, ban, IP bans and the mod\'s own ban list', icon: Gavel, perm: 'PLAYERS_VIEW' },
    { href: '/paldefender?tab=messages', label: 'Messages', text: 'Broadcasts, alerts and direct messages', icon: MessageSquare, perm: 'CONSOLE_SEND' },
    { href: '/paldefender?tab=motd', label: 'MOTD', text: 'The messages a player gets when they join', icon: MessageSquareText, perm: 'MODS_VIEW' },
    { href: '/paldefender?tab=rest', label: 'REST API', text: 'Switch it on, pick the port, manage tokens, try a route', icon: PlugZap, perm: 'MODS_VIEW' },
    { href: '/paldefender?tab=commands', label: 'Commands', text: 'Its 78 admin commands over RCON, built field by field', icon: TerminalSquare, perm: 'MODS_VIEW' },
    { href: '/paldefender?tab=pals', label: 'Pals', text: 'Templates, summons and import rules; give and summon', icon: Puzzle, perm: 'MODS_VIEW' },
    { href: '/paldefender?tab=settings', label: 'Settings', text: 'Config.json: anti-cheat, logging, webhooks, limits', icon: Settings2, perm: 'MODS_VIEW' },
    { href: '/paldefender?tab=logs', label: 'Logs', text: 'The main log and the REST API log', icon: ScrollText, perm: 'CONSOLE_VIEW' },
  ];
  const areas = $derived(AREAS.filter((a) => $activePermissions.includes(a.perm)));
</script>

{#if overview.installed && !overview.loadable}
  <Callout tone="danger">
    <p class="mb-1 font-semibold">PalDefender.dll is present but its proxy DLL is missing.</p>
    <p>
      The game loads the mod through <code>d3d9.dll</code> (or <code>version.dll</code>) beside it; without that file the mod
      never loads. Copy it back into <code>Pal/Binaries/Win64</code> — the proxy can be lost when server files are copied
      between volumes — then restart.
    </p>
  </Callout>
{:else if !overview.configured}
  <Callout tone="warning">
    The mod is installed but has not written its settings yet: start the server once and
    <code>PalDefender/Config.json</code>, the REST API folder and the example token appear.
  </Callout>
{/if}

<div class="grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(11rem,1fr))]">
  {#each facts as [label, value, good, hint] (label)}
    <StatTile {label} {value} {hint} mono={false} valueClass="text-sm" tone={good ? 'text-success-400' : 'text-error-400'} />
  {/each}
</div>

<div class="grid grid-cols-1 gap-4 xl:grid-cols-2">
  <RestTestCard />
  <div class="card text-sm leading-relaxed">
    <h2 class="card-header">How to reach the REST API</h2>
    <ul class="text-surface-200 list-disc space-y-2 pl-5">
      <li>
        PalDefender's own routes are <code>/v1/pdapi/*</code> — not the game's <code>/v1/api/*</code>. It listens inside the
        server container (default port <code>17993</code>) and takes <code>Authorization: Bearer &lt;token&gt;</code>.
        Never publish that port; the panel proxies it, so nothing needs to be exposed.
      </li>
      <li>
        Through the panel: <code>GET /api/v1/server/rest/pdapi/players</code> with your login token and the
        <code>X-Instance</code> header. Each route is gated by the matching panel permission
        (players → <code>PLAYERS_VIEW</code>, kick → <code>PLAYERS_KICK</code>, give/summon → <code>MODS_MANAGE</code>).
      </li>
      <li>
        The mod reads <code>RESTConfig.json</code> and its tokens only when the server starts — restart after changing them.
        Its logs are under <code>{PD_LOG_DIRS.main}</code>.
      </li>
    </ul>
  </div>
</div>

<div class="card">
  <h2 class="card-header">Explore</h2>
  <div class="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
    {#each areas as a (a.href)}
      <a href={a.href} class="hover:border-primary-500/50 border-surface-700/50 bg-surface-900/40 flex items-center gap-3 rounded border p-3 transition-colors">
        <a.icon size={18} class="text-primary-300 shrink-0" />
        <span class="min-w-0 flex-1">
          <span class="text-surface-50 block text-sm font-semibold">{a.label}</span>
          <span class="text-muted block text-xs leading-snug">{a.text}</span>
        </span>
        <ArrowRight size={14} class="text-muted shrink-0" />
      </a>
    {/each}
  </div>
</div>
