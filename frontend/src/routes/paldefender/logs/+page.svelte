<script lang="ts">
  /**
   * PalDefender's own logs: its main log, and the REST API log on builds
   * that write one — the file that explains why a REST call did or did not
   * work. The shared LogTail polls the newest file in the chosen folder.
   */
  import { getContext } from 'svelte';
  import { OVERVIEW_KEY, type OverviewStore } from '$lib/paldefender/context';
  import { PD_LOG_DIRS } from '$lib/paldefender/api';
  import { activeInstanceId } from '$stores/instances';
  import LogTail from '$components/ui/LogTail.svelte';
  import type { LogSource } from '$components/ui/types';

  const overview = getContext<OverviewStore>(OVERVIEW_KEY);

  const sources = $derived<LogSource[]>([
    {
      id: 'main',
      label: 'PalDefender log',
      latestDir: PD_LOG_DIRS.main,
      missing: 'No PalDefender log yet — it appears once the server has started with the mod.',
    },
    ...($overview?.logs.restapi
      ? [{
          id: 'restapi',
          label: 'REST API log',
          latestDir: PD_LOG_DIRS.restapi,
          missing: 'No REST API log on this build yet — PalDefender writes its REST output into the main log unless Logs/RESTAPI exists.',
        }]
      : []),
  ]);
  // Without a REST API folder those lines sit in the main log.
  const note = $derived($overview && !$overview.logs.restapi
    ? 'This build has no Logs/RESTAPI folder; look for [RESTAPI] Running PalDefender RESTAPI on port … in the main log'
    : '');
</script>

<LogTail instanceId={$activeInstanceId} sources={sources.map((s) => ({ ...s, note: s.id === 'main' ? note : '' }))} />
