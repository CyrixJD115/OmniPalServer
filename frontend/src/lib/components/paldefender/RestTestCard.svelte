<script lang="ts">
  /**
   * Connection test for PalDefender's REST API. The mod answers 404 for a
   * disabled API, a wrong port and a bad token alike; this reports what
   * actually happened.
   */
  import { pd, type PdTestReport } from '$lib/paldefender/api';
  import { activePermissions } from '$stores/instances';
  import { isServerRunning } from '$stores/index';
  import { CheckCircle2, XCircle, PlugZap } from '@lucide/svelte';
  import JsonView from './JsonView.svelte';

  let { onok }: { onok?: (report: PdTestReport) => void } = $props();

  let report = $state<PdTestReport | null>(null);
  let busy = $state(false);

  // One probe on open: it is a read-only call and the answer is the point
  // of the card. Re-run after anything touching REST config.
  async function run() {
    busy = true;
    try {
      report = await pd.testRest();
      if (report.ok) onok?.(report);
    } catch (e: any) {
      report = { ok: false, port: 0, enabled: false, token: null, problem: 'error', message: e.message, version: null };
    }
    busy = false;
  }

  $effect(() => {
    $isServerRunning;
    void run();
  });
</script>

<div class="card space-y-3">
  <div class="flex items-center justify-between gap-3">
    <h2 class="card-header !mb-0 flex items-center gap-2"><PlugZap size={14} class="text-teal-400" /> REST API connection</h2>
    <button onclick={run} disabled={busy || !$activePermissions.includes('MODS_VIEW')}
            class="btn-ghost text-xs px-3 py-1.5 border border-deep-600/30 disabled:opacity-40">
      {busy ? 'Testing…' : 'Test again'}
    </button>
  </div>

  {#if !report}
    <p class="text-xs text-deep-400">Testing…</p>
  {:else if report.ok}
    <p class="text-xs text-teal-300 flex items-start gap-2"><CheckCircle2 size={14} class="shrink-0 mt-0.5" /> {report.message}</p>
    {#if report.version && Object.keys(report.version as object).length}
      <JsonView value={report.version} />
    {/if}
  {:else}
    <div class="text-xs text-red-200 flex items-start gap-2">
      <XCircle size={14} class="shrink-0 mt-0.5" />
      <div>
        <p>{report.message}</p>
        <p class="mt-1 font-mono text-[10px] text-deep-400 uppercase tracking-wider">
          problem: {report.problem} · port {report.port} · token {report.token ?? '—'} · enabled {report.enabled ? 'yes' : 'no'}
        </p>
      </div>
    </div>
  {/if}
</div>
