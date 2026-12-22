<script lang="ts">
  import { trackDraft } from '$lib/drafts';
  trackDraft(() => dirty);
  /**
   * The scheduled-restart editor: every N hours or minutes counted on the
   * wall clock of a named time zone from one time of day ("every 6 hours
   * starting at 2 PM" is 14:00, 20:00, 02:00, 08:00 there). The zone is the
   * setter's browser zone by default, so "2 PM" means what they see on
   * their own clock; daylight saving is handled by the zone's rules, not a
   * fixed offset. Only the schedule lives here — its live state (next run,
   * last result) comes from the status stream.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId } from '$stores/instances';
  import type { RestartSchedule, SupervisorSettings } from '$types/index';
  import { unique } from '$lib/keys';
  import { Save } from '@lucide/svelte';
  import Field from '$components/ui/Field.svelte';
  import Switch from '$components/ui/Switch.svelte';
  import Callout from '$components/ui/Callout.svelte';

  let { canEdit, onsaved }: { canEdit: boolean; onsaved?: () => void } = $props();

  function browserZone(): string {
    return Intl.DateTimeFormat?.().resolvedOptions().timeZone || 'UTC';
  }
  function defaultSchedule(): RestartSchedule {
    return {
      enabled: false,
      every_minutes: 360,
      at: '04:00',
      timezone: browserZone(),
      warn_minutes: 10,
      message: 'The server restarts in {m} minute(s). Please save your progress!',
    };
  }

  // Every IANA zone the browser knows, grouped by region for the picker.
  // Older browsers without Intl.supportedValuesOf get a short common list.
  const FALLBACK_ZONES = [
    'UTC', 'America/New_York', 'America/Chicago', 'America/Denver', 'America/Los_Angeles',
    'America/Sao_Paulo', 'Europe/London', 'Europe/Berlin', 'Europe/Paris', 'Europe/Warsaw',
    'Africa/Johannesburg', 'Asia/Dubai', 'Asia/Kolkata', 'Asia/Singapore', 'Asia/Tokyo',
    'Australia/Sydney', 'Pacific/Auckland',
  ];
  function allZones(): string[] {
    try {
      const list = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf?.('timeZone');
      if (list?.length) return list;
    } catch { /* fall through */ }
    return FALLBACK_ZONES;
  }
  /** "UTC+05:30" for the zone right now; empty when the browser cannot say. */
  const offsets = new Map<string, string>();
  function offsetLabel(zone: string): string {
    if (!offsets.has(zone)) offsets.set(zone, computeOffset(zone));
    return offsets.get(zone)!;
  }
  function computeOffset(zone: string): string {
    try {
      const part = new Intl.DateTimeFormat('en-US', { timeZone: zone, timeZoneName: 'longOffset' })
        .formatToParts(new Date())
        .find((p) => p.type === 'timeZoneName')?.value;
      return part === 'GMT' ? 'UTC+00:00' : (part ?? '').replace('GMT', 'UTC');
    } catch {
      return '';
    }
  }
  type ZoneGroup = { region: string; zones: { id: string; label: string }[] };
  function groupZones(ids: string[]): ZoneGroup[] {
    const groups = new Map<string, ZoneGroup['zones']>();
    for (const id of unique(ids).sort()) {
      const slash = id.indexOf('/');
      const region = slash > 0 ? id.slice(0, slash) : 'Other';
      const offset = offsetLabel(id);
      const label = `${id.replaceAll('_', ' ')}${offset ? ` (${offset})` : ''}`;
      if (!groups.has(region)) groups.set(region, []);
      groups.get(region)!.push({ id, label });
    }
    return [...groups].sort(([a], [b]) => a.localeCompare(b)).map(([region, zones]) => ({ region, zones }));
  }
  const ZONE_IDS = allZones();

  let saved = $state<RestartSchedule | null>(null);
  let schedule = $state<RestartSchedule>(defaultSchedule());
  let loading = $state(true);
  let saving = $state(false);

  async function load() {
    const mine = ++epoch;
    try {
      const s = (await api.getServerSettings()) as unknown as SupervisorSettings;
      if (mine !== epoch) return;
      const merged: RestartSchedule & { status?: unknown } = { ...defaultSchedule(), ...((s.restart_schedule ?? {}) as Partial<RestartSchedule>) };
      // The live state travels with the settings; the editor only owns the schedule.
      const { status: _status, ...rest } = merged;
      schedule = rest;
      saved = structuredClone(rest);
      unit = schedule.every_minutes % 60 === 0 ? 'hours' : 'minutes';
    } catch (e: any) {
      addToast(`Could not load the restart schedule: ${e.message}`, 'error');
    }
    if (mine === epoch) loading = false;
  }
  let epoch = 0;
  $effect(() => {
    $activeInstanceId;
    loading = true;
    void load();
  });

  // Hours when the interval divides evenly, minutes otherwise.
  let unit = $state<'hours' | 'minutes'>('hours');
  const intervalValue = $derived(unit === 'hours' ? schedule.every_minutes / 60 : schedule.every_minutes);
  function setIntervalValue(raw: string, nextUnit: 'hours' | 'minutes') {
    const n = Math.max(0, Number(raw) || 0);
    schedule.every_minutes = nextUnit === 'hours' ? Math.round(n * 60) : Math.round(n);
  }

  const dirty = $derived(saved !== null && JSON.stringify(schedule) !== JSON.stringify(saved));
  // The saved zone and the browser's are always offered, even when the
  // browser's list spells them differently (an alias such as Asia/Calcutta).
  const zoneGroups = $derived(groupZones([...ZONE_IDS, 'UTC', browserZone(), schedule.timezone || browserZone()]));

  function localTime(hhmm: string): string {
    const [h, m] = hhmm.split(':').map(Number);
    if (!Number.isFinite(h) || !Number.isFinite(m)) return hhmm;
    return new Date(2000, 0, 1, h, m).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  }
  const intervalText = $derived(
    schedule.every_minutes >= 60 && schedule.every_minutes % 60 === 0
      ? `${schedule.every_minutes / 60} hour${schedule.every_minutes / 60 === 1 ? '' : 's'}`
      : `${schedule.every_minutes} minute${schedule.every_minutes === 1 ? '' : 's'}`,
  );
  const preview = $derived((schedule.message || '').replaceAll('{m}', String(schedule.warn_minutes)));
  const invalid = $derived(!(schedule.every_minutes > 0) || !/^\d{2}:\d{2}$/.test(schedule.at));

  async function save() {
    saving = true;
    try {
      const { status: _status, ...rest } = schedule;
      await api.updateServerSettings({ restart_schedule: { ...rest, timezone: rest.timezone || browserZone() } });
      addToast('Restart schedule saved', 'success');
      await load();
      onsaved?.();
    } catch (e: any) {
      addToast(`Save failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    saving = false;
  }
</script>

<div class="card space-y-5">
  <div class="flex items-center justify-between gap-3">
    <h2 class="card-header mb-0! flex items-center gap-2">Schedule</h2>
    <Switch bind:checked={schedule.enabled} disabled={!canEdit} name="Scheduled restart" text={(on) => (on ? 'Enabled' : 'Disabled')} />
  </div>

  {#if loading}
    <div class="bg-surface-900/40 h-40 animate-pulse rounded"></div>
  {:else}
    <div class="grid grid-cols-1 gap-x-6 gap-y-5 sm:grid-cols-2">
      <Field label="Every" group>
        <div class="grid grid-cols-[minmax(0,1fr)_auto] gap-2">
          <input type="number" min="1" max="43200" value={intervalValue} disabled={!canEdit}
                 oninput={(e) => setIntervalValue(e.currentTarget.value, unit)} class="input font-mono" />
          <select bind:value={unit} disabled={!canEdit} class="input w-auto" aria-label="Interval unit">
            <option value="hours">hours</option><option value="minutes">minutes</option>
          </select>
        </div>
      </Field>
      <Field label="Starting at" hint="The first restart of the day; the rest follow every interval.">
        <input type="time" bind:value={schedule.at} disabled={!canEdit} class="input font-mono" />
      </Field>
      <Field label="Time zone" hint="The zone “Starting at” is read in; daylight saving follows its rules.">
        <select bind:value={schedule.timezone} disabled={!canEdit} class="input font-mono" aria-label="Time zone">
          <optgroup label="Suggested">
            <option value={browserZone()}>{browserZone().replaceAll('_', ' ')} — this browser</option>
            {#if browserZone() !== 'UTC'}<option value="UTC">UTC</option>{/if}
          </optgroup>
          {#each zoneGroups as g (g.region)}
            <optgroup label={g.region}>
              {#each g.zones as z (z.id)}<option value={z.id}>{z.label}</option>{/each}
            </optgroup>
          {/each}
        </select>
      </Field>
      <Field label="Warn players" hint="Minutes before the restart of the first warning; more follow at 5 and 1. 0 turns warnings off.">
        <div class="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2">
          <input type="number" min="0" max="120" bind:value={schedule.warn_minutes} disabled={!canEdit} class="input font-mono" />
          <span class="text-muted text-xs">min</span>
        </div>
      </Field>
    </div>

    <Field label="Warning message" group>
      <input type="text" bind:value={schedule.message} maxlength="200" disabled={!canEdit} class="input" />
    </Field>
    <p class="hint">
      <code>{'{m}'}</code> becomes the minutes remaining. Players will see:
      <q class="text-surface-100">{preview || '—'}</q>
    </p>

    <div class="well space-y-1.5 p-4 text-sm">
      <p class="text-surface-100">
        Every <b>{intervalText}</b> starting at <b>{localTime(schedule.at)}</b> in
        <code>{schedule.timezone || browserZone()}</code>.
      </p>
      <p class="text-muted">
        Only a running server is restarted — a stopped one is left alone — and the world is saved
        first. The schedule follows the clock, so a manual restart does not push the next slot out.
      </p>
    </div>

    {#if canEdit}
      <div class="flex flex-wrap items-center gap-3">
        <button type="button" onclick={save} disabled={saving || !dirty || invalid} class="btn btn-primary gap-2">
          <Save size={13} /> Save schedule
        </button>
        {#if dirty}<span class="text-warning-300 text-xs font-semibold tracking-wider uppercase">Unsaved changes</span>{/if}
        {#if invalid}<span class="text-error-400 text-xs">Enter an interval above zero and a time as HH:MM.</span>{/if}
      </div>
    {:else}
      <Callout tone="info">You need <code>SERVER_MANAGE</code> on this instance to change the schedule.</Callout>
    {/if}
  {/if}
</div>
