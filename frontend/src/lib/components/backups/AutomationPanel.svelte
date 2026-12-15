<script lang="ts">
  /**
   * Backup automation, a tab of the Maintenance page: when the panel archives
   * the server by itself, and the commands that run around every archive —
   * "Back up now" and the scheduled ones alike.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId, activePermissions } from '$stores/instances';
  import { backupSettings } from '$stores/backup';
  import CommandEditor from './CommandEditor.svelte';
  import ScheduleCard from './ScheduleCard.svelte';
  import type { CommandEntry } from '$types/index';
  import { ListChecks, TerminalSquare } from '@lucide/svelte';

  // Same rule as the server: INSTANCES_CONFIGURE on this instance (every
  // owner holds it, whatever their global role) or the legacy SETTINGS_EDIT.
  const canEdit = $derived($activePermissions.includes('INSTANCES_CONFIGURE') || $activePermissions.includes('SETTINGS_EDIT'));

  let cmdBefore = $state<CommandEntry[]>([]);
  let cmdAfter = $state<CommandEntry[]>([]);

  // Everything here is instance-scoped; the epoch drops stale responses.
  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    const mine = ++epoch;
    void load(mine);
  });

  async function load(mine: number) {
    try {
      const s = await api.getBackupSettings();
      if (mine !== epoch) return;
      backupSettings.set(s);
      cmdBefore = s.pre_post?.before ?? [];
      cmdAfter = s.pre_post?.after ?? [];
    } catch (e: any) {
      if (mine === epoch) addToast(`Failed to load the backup hooks: ${e.message}`, 'error');
    }
  }

  async function saveHooks() {
    try {
      await api.updateBackupSettings({ pre_post: { before: cmdBefore, after: cmdAfter } });
      addToast('Hooks saved', 'success');
    } catch (e: any) { addToast(`Failed to save: ${e.message.replace(/^API Error \d+: /, '')}`, 'error'); }
  }
</script>

<div class="flex flex-col gap-4">
  <ScheduleCard canEdit={canEdit} instanceId={$activeInstanceId} />

  <div class="grid grid-cols-1 gap-4 lg:grid-cols-3">
    <div class="card lg:col-span-2">
      <div class="mb-3 flex items-center justify-between">
        <h2 class="card-header mb-0! flex items-center gap-2"><TerminalSquare size={14} /> Before / after hooks</h2>
        {#if canEdit}<button onclick={saveHooks} class="btn btn-primary btn-sm">Save hooks</button>{/if}
      </div>
      <CommandEditor label="" before={cmdBefore} after={cmdAfter} onchange={(b, a) => { cmdBefore = b; cmdAfter = a; }} />
    </div>
    <div class="card text-xs space-y-2 text-surface-300 leading-relaxed">
      <h2 class="card-header flex items-center gap-2"><ListChecks size={14} /> Optional</h2>
      <p>Hooks run around “Back up now” and scheduled exports. When the server is running, the panel asks the game to save first (REST), then archives the save tree, even if a backup fails otherwise.</p>
      <p>Use hooks for extras: announce the backup in-game (<code>announce</code> → <code>Backing up…</code>), wait, or run a script inside the panel container (<code>command</code>, if enabled on this host).</p>
    </div>
  </div>
</div>
