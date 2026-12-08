<script lang="ts">
  /**
   * Scheduled restart: every N hours counted on the wall clock of a named
   * time zone from one time of day ("every 6 hours starting at 2 PM" is
   * 14:00, 20:00, 02:00, 08:00 there). The zone is the setter's browser zone
   * by default, so "2 PM" means what they see on their own clock; daylight
   * saving is handled by the zone's rules, not a fixed offset.
   */
  import { api } from '$lib/api/client';
  import { addToast } from '$stores/toast';
  import { activeInstanceId } from '$stores/instances';
  import type { RestartSchedule, SupervisorSettings } from '$types/index';
  import { unique } from '$lib/keys';
  import { CalendarClock, Save } from '@lucide/svelte';

  let { canEdit }: { canEdit: boolean } = $props();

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

  // Offered in the picker, the browser's own zone last. Deduplicated: the
  // browser zone is often one of these, and a keyed list with two equal
  // keys throws and takes the whole section down with it.
  const COMMON_ZONES = [
    'UTC', 'America/New_York', 'America/Chicago', 'America/Denver', 'America/Los_Angeles',
    'America/Sao_Paulo', 'Europe/London', 'Europe/Berlin', 'Europe/Paris', 'Europe/Warsaw',
    'Africa/Johannesburg', 'Asia/Dubai', 'Asia/Kolkata', 'Asia/Singapore', 'Asia/Tokyo',
    'Australia/Sydney', 'Pacific/Auckland',
  ];

  let settings = $state<SupervisorSettings | null>(null);
  let schedule = $state<RestartSchedule>(defaultSchedule());
  let saving = $state(false);
  let dirty = $state(false);

  async function load() {
    try {
      const s = (await api.getServerSettings()) as unknown as SupervisorSettings;
      settings = s;
      schedule = { ...(defaultSchedule()), ...((s.restart_schedule ?? {}) as Partial<RestartSchedule>) };
      unit = schedule.every_minutes % 60 === 0 ? 'hours' : 'minutes';
      dirty = false;
    } catch (e: any) {
      addToast(`Could not load the restart schedule: ${e.message}`, 'error');
    }
  }
  $effect(() => {
    $activeInstanceId;
    void load();
  });

  // Hours when the interval divides evenly, minutes otherwise.
  let unit = $state<'hours' | 'minutes'>('hours');
  const intervalValue = $derived(unit === 'hours' ? schedule.every_minutes / 60 : schedule.every_minutes);
  function setIntervalValue(raw: string, nextUnit: 'hours' | 'minutes') {
    const n = Math.max(0, Number(raw) || 0);
    schedule.every_minutes = nextUnit === 'hours' ? Math.round(n * 60) : Math.round(n);
    dirty = true;
  }

  const status = $derived(settings?.restart_schedule?.status ?? null);
  const zones = $derived(unique([...COMMON_ZONES, browserZone()]));

  function rel(iso: string | null | undefined): string {
    if (!iso) return '—';
    const d = new Date(iso);
    const mins = Math.round((d.getTime() - Date.now()) / 60_000);
    const abs = Math.abs(mins);
    const span = abs < 60 ? `${abs} min` : abs < 1440 ? `${Math.round(abs / 60)} h` : `${Math.round(abs / 1440)} d`;
    return `${d.toLocaleString()} (${mins >= 0 ? 'in ' + span : span + ' ago'})`;
  }
  function localTime(hhmm: string): string {
    const [h, m] = hhmm.split(':').map(Number);
    if (!Number.isFinite(h) || !Number.isFinite(m)) return hhmm;
    return new Date(2000, 0, 1, h, m).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  }

  async function save() {
    saving = true;
    try {
      const { status: _status, ...rest } = schedule;
      await api.updateServerSettings({
        restart_schedule: { ...rest, timezone: rest.timezone || browserZone() },
      });
      addToast('Restart schedule saved', 'success');
      await load();
    } catch (e: any) {
      addToast(`Save failed: ${e.message.replace(/^API Error \d+: /, '')}`, 'error');
    }
    saving = false;
  }
</script>

<div class="card space-y-4">
  <div class="flex items-center justify-between">
    <h2 class="card-header !mb-0 flex items-center gap-2"><CalendarClock size={14} /> Scheduled restart</h2>
    <label class="flex items-center gap-2 text-xs cursor-pointer select-none">
      <input type="checkbox" bind:checked={schedule.enabled} onchange={() => (dirty = true)} disabled={!canEdit} class="accent-pal-500" />
      <span class="uppercase tracking-wider font-semibold {schedule.enabled ? 'text-teal-300' : 'text-deep-300'}">{schedule.enabled ? 'Enabled' : 'Disabled'}</span>
    </label>
  </div>

  <div class="grid grid-cols-1 sm:grid-cols-4 gap-3 text-xs">
    <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1">Every</span>
      <div class="flex">
        <input type="number" min="1" max="43200" value={intervalValue}
               oninput={(e) => setIntervalValue(e.currentTarget.value, unit)} disabled={!canEdit} class="input w-full text-xs py-1.5 rounded-r-none" />
        <select bind:value={unit} onchange={() => (dirty = true)} disabled={!canEdit} class="input text-xs py-1.5 rounded-l-none border-l-0" aria-label="Interval unit">
          <option value="hours">hours</option><option value="minutes">minutes</option>
        </select>
      </div>
    </label>
    <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1" title="The first restart of the day; the rest follow every interval above">Starting at</span>
      <input type="time" bind:value={schedule.at} oninput={() => (dirty = true)} disabled={!canEdit} class="input w-full text-xs py-1.5" /></label>
    <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1">Time zone</span>
      <input type="text" bind:value={schedule.timezone} oninput={() => (dirty = true)} disabled={!canEdit} list="tz-list" spellcheck="false" class="input w-full text-xs py-1.5 font-mono" />
      <datalist id="tz-list">
        {#each zones as z (z)}
          <option value={z}></option>
        {/each}
      </datalist>
    </label>
    <label class="block"><span class="block text-deep-400 uppercase tracking-wider mb-1" title="How long before the restart the first in-game warning is broadcast; further warnings follow at 5 and 1 minute. 0 turns warnings off.">Warn players (min)</span>
      <input type="number" min="0" max="120" bind:value={schedule.warn_minutes} oninput={() => (dirty = true)} disabled={!canEdit} class="input w-full text-xs py-1.5" /></label>
  </div>

  <label class="block text-xs"><span class="block text-deep-400 uppercase tracking-wider mb-1">Warning message <span class="normal-case tracking-normal">— <code class="font-mono">{'{m}'}</code> becomes the minutes remaining</span></span>
    <input type="text" bind:value={schedule.message} oninput={() => (dirty = true)} maxlength="200" disabled={!canEdit} class="input w-full text-xs py-1.5" /></label>

  <p class="text-[11px] text-deep-400 leading-relaxed">
    Every {schedule.every_minutes >= 60 && schedule.every_minutes % 60 === 0 ? `${schedule.every_minutes / 60} hours` : `${schedule.every_minutes} minutes`}
    starting at <b class="text-strong">{localTime(schedule.at)}</b> in <code class="font-mono">{schedule.timezone || browserZone()}</code>.
    Only a running server is restarted — a stopped one is left alone — and the world is saved first.
    The schedule follows the clock, so a manual restart does not push the next slot out.
  </p>

  <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 text-xs border-t border-deep-700/40 pt-3">
    <div><span class="text-deep-400 block">Next restart</span><span class="text-strong">{schedule.enabled ? rel(status?.next_run) : '—'}</span></div>
    <div><span class="text-deep-400 block">Last run</span><span class="text-strong">{rel(status?.last_run)}</span></div>
    <div><span class="text-deep-400 block">Last result</span>
      <span class={status?.last_result?.startsWith('failed') ? 'text-red-300' : status?.last_result?.startsWith('skipped') ? 'text-yellow-300' : 'text-strong'}>
        {status?.deferred ? 'waiting for another operation' : status?.last_result ?? '—'}
      </span>
    </div>
  </div>

  {#if canEdit}
    <div class="flex items-center gap-3">
      <button onclick={save} disabled={saving || !dirty} class="btn-primary text-xs py-1.5 px-4 flex items-center gap-1.5 disabled:opacity-40"><Save size={12} /> Save schedule</button>
      {#if dirty}<span class="text-[10px] text-yellow-300 uppercase tracking-wider">Unsaved changes</span>{/if}
    </div>
  {:else}
    <p class="text-[11px] text-deep-400">You need SERVER_MANAGE on this instance to change the schedule.</p>
  {/if}
</div>
