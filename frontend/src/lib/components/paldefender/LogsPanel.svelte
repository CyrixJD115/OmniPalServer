<script lang="ts">
  /**
   * PalDefender's own logs: its main log, and the REST API log on builds
   * that write one — the file that explains why a REST call did or did not
   * work. The shared LogTail polls the newest file in the chosen folder.
   */
  import { PD_LOG_DIRS } from '$lib/paldefender/api';
  import { activeInstanceId } from '$stores/instances';
  import LogTail from '$components/ui/LogTail.svelte';
  import type { LogSource } from '$components/ui/types';

  /** Whether this build keeps a REST API log folder of its own. */
  let { restLog = false }: { restLog?: boolean } = $props();

  const sources = $derived<LogSource[]>([
    {
      id: 'main',
      label: 'PalDefender log',
      latestDir: PD_LOG_DIRS.main,
      missing: 'No PalDefender log yet — it appears once the server has started with the mod.',
    },
    ...(restLog
      ? [{
          id: 'restapi',
          label: 'REST API log',
          latestDir: PD_LOG_DIRS.restapi,
          missing: 'No REST API log on this build yet — PalDefender writes its REST output into the main log unless Logs/RESTAPI exists.',
        }]
      : []),
  ]);
  // Without a REST API folder those lines sit in the main log.
  const note = $derived(restLog ? '' : 'This build has no Logs/RESTAPI folder; look for [RESTAPI] Running PalDefender RESTAPI on port … in the main log');
</script>

<LogTail instanceId={$activeInstanceId} sources={sources.map((s) => ({ ...s, note: s.id === 'main' ? note : '' }))} />
