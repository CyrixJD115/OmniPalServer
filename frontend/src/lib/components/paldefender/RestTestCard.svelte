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
  import { cn } from '$lib/utils';
  import JsonView from './JsonView.svelte';

  let { onok }: { onok?: (report: PdTestReport) => void } = $props();

  let report = $state<PdTestReport | null>(null);
  let busy = $state(false);

  // One probe on open: it is a read-only call and the answer is the point
  // of the card. Re-run after anything touching REST config.
  let epoch = 0;
  async function run() {
    const mine = ++epoch;
    busy = true;
    try {
      const next = await pd.testRest();
      if (mine !== epoch) return;
      report = next;
      if (report.ok) onok?.(report);
    } catch (e: any) {
      if (mine !== epoch) return;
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
    <h2 class="card-header mb-0! flex items-center gap-2"><PlugZap size={14} class={report?.ok ? 'text-success-300' : 'text-primary-300'} /> REST API connection</h2>
    <button type="button" onclick={run} disabled={busy || !$activePermissions.includes('MODS_VIEW')} class="btn btn-ghost btn-sm">
      {busy ? 'Testing…' : 'Test again'}
    </button>
  </div>

  {#if !report}
    <p class="hint">Testing…</p>
  {:else if report.ok}
    <p class="text-success-300 flex items-start gap-2 text-sm"><CheckCircle2 size={14} class="mt-0.5 shrink-0" /> {report.message}</p>
    {#if report.version && Object.keys(report.version as object).length}
      <JsonView value={report.version} />
    {/if}
  {:else}
    <div class="text-surface-100 flex items-start gap-2 text-sm">
      <XCircle size={14} class="text-error-300 mt-0.5 shrink-0" />
      <div>
        <p>{report.message}</p>
        <p class="text-muted mt-1 font-mono text-xs tracking-wider uppercase">
          problem: {report.problem} · port {report.port} · token {report.token ?? '—'} · enabled {report.enabled ? 'yes' : 'no'}
        </p>
      </div>
    </div>
  {/if}
</div>
