<script lang="ts">
  /** What is installed, whether the game will load it, and how to reach it. */
  import { PD_LOG_DIRS, type PdOverview } from '$lib/paldefender/api';
  import RestTestCard from './RestTestCard.svelte';

  let { overview }: { overview: PdOverview } = $props();

  const facts = $derived<[string, string, boolean][]>([
    ['PalDefender.dll', overview.installed ? 'present' : 'missing', overview.installed],
    ['Proxy DLL', overview.proxy_dll ? `${overview.proxy_dll}.dll` : 'missing', overview.loadable],
    ['Version', overview.version ?? 'unknown', !!overview.version],
    ['Config written', overview.configured ? 'yes' : 'not yet', overview.configured],
    ['REST API', overview.rest.enabled ? `enabled · port ${overview.rest.port}` : `disabled · port ${overview.rest.port}`, overview.rest.enabled],
    ['REST tokens', String(overview.rest.tokens), overview.rest.tokens > 0],
    ['Pal files', `${overview.pals.templates} templates · ${overview.pals.summons} summons · ${overview.pals.rules} rules`, true],
    ['Log folders', [overview.logs.main && 'main', overview.logs.restapi && 'REST API'].filter(Boolean).join(' · ') || 'none yet', overview.logs.main],
  ]);
</script>

{#if overview.installed && !overview.loadable}
  <div class="card border-l-4 border-red-500 text-xs text-red-200">
    <b class="text-strong">PalDefender.dll is present but its proxy DLL is missing.</b>
    The game loads the mod through <code class="font-mono">d3d9.dll</code> (or <code class="font-mono">version.dll</code>) beside it;
    without that file the mod never loads. Copy it back into <code class="font-mono">Pal/Binaries/Win64</code> — the proxy can be lost
    when server files are copied between volumes — then restart.
  </div>
{:else if !overview.configured}
  <div class="card border-l-4 border-yellow-500 text-xs text-deep-200">
    The mod is installed but has not written its settings yet: start the server once and
    <code class="font-mono">PalDefender/Config.json</code>, the REST API folder and the example token appear.
  </div>
{/if}

<div class="grid grid-cols-2 lg:grid-cols-4 gap-3">
  {#each facts as [label, value, good] (label)}
    <div class="card !p-3">
      <p class="text-[10px] uppercase tracking-wider text-deep-400">{label}</p>
      <p class="mt-1 text-sm font-semibold truncate {good ? 'text-strong' : 'text-deep-400'}" title={value}>{value}</p>
    </div>
  {/each}
</div>

<RestTestCard />

<div class="card text-xs space-y-2 text-deep-300 leading-relaxed">
  <h2 class="card-header">How to reach the REST API</h2>
  <p>
    PalDefender's own routes are <code class="font-mono text-pal-300">/v1/pdapi/*</code> — not the game's
    <code class="font-mono">/v1/api/*</code>. It listens inside the server container (default port
    <code class="font-mono">17993</code>) and takes <code class="font-mono">Authorization: Bearer &lt;token&gt;</code>.
    Never publish that port; the panel proxies it, so nothing needs to be exposed.
  </p>
  <p>
    Through the panel: <code class="font-mono">GET /api/v1/server/rest/pdapi/players</code> with your login token and the
    <code class="font-mono">X-Instance</code> header. Each route is gated by the matching panel permission
    (players → <code class="font-mono">PLAYERS_VIEW</code>, kick → <code class="font-mono">PLAYERS_KICK</code>, give/summon → <code class="font-mono">MODS_MANAGE</code>).
  </p>
  <p>
    The mod reads <code class="font-mono">RESTConfig.json</code> and its tokens only when the server starts — restart after changing them.
    Its logs are under <code class="font-mono">{PD_LOG_DIRS.main}</code>; on the Console page the PalDefender tab can show the REST API log too.
  </p>
</div>
