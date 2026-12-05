/**
 * World settings (PalWorldSettings.ini) helpers for the World Settings page:
 * group labels, value comparison, client-side validation (the API re-checks
 * everything) and filtering. Pure functions, unit-tested.
 */
import type { WorldSettingEntry, WorldSettingGroup } from '../types/index.ts';

export const GROUPS: Array<{ id: WorldSettingGroup; label: string }> = [
  { id: 'server', label: 'Server' },
  { id: 'access', label: 'Access' },
  { id: 'world', label: 'World & events' },
  { id: 'rates', label: 'Rates' },
  { id: 'players', label: 'Players' },
  { id: 'bases', label: 'Bases & guilds' },
  { id: 'pvp', label: 'PvP' },
  { id: 'performance', label: 'Performance' },
  { id: 'network', label: 'APIs & logs' },
  { id: 'advanced', label: 'Advanced' },
];

export function groupLabel(id: WorldSettingGroup): string {
  return GROUPS.find((g) => g.id === id)?.label ?? id;
}

/** Value equality across the JSON shapes the API uses (numbers, lists…). */
export function sameValue(a: unknown, b: unknown): boolean {
  if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) < 1e-9;
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => v === b[i]);
  return a === b;
}

/** The value as currently edited (unsaved edit, else what the file holds). */
export function effective(e: WorldSettingEntry, edits: Record<string, unknown>): unknown {
  return e.key in edits ? edits[e.key] : e.value;
}

/** Differs from the game's default (drives the reset button). */
export function differsFromDefault(e: WorldSettingEntry, edits: Record<string, unknown>): boolean {
  if (!e.resettable || e.unknown || e.default_value === null) return false;
  return !sameValue(effective(e, edits), e.default_value);
}

/** A message when the edited value would be refused, else null. */
export function validate(e: WorldSettingEntry, value: unknown): string | null {
  if (e.kind === 'int' || e.kind === 'float') {
    const n = typeof value === 'number' ? value : Number(value);
    if (value === '' || value === null || !Number.isFinite(n)) return 'Enter a number';
    if (e.kind === 'int' && !Number.isInteger(n)) return 'Whole numbers only';
    if (e.min !== null && n < e.min) return `Minimum is ${e.min}`;
    if (e.max !== null && n > e.max) return `Maximum is ${e.max}`;
  }
  if (e.kind === 'list' && e.choices && Array.isArray(value) && value.length === 0) {
    return 'Pick at least one';
  }
  if (e.kind === 'list' && !e.choices && Array.isArray(value)) {
    const bad = value.find((v) => !/^[A-Za-z0-9_]+$/.test(String(v)));
    if (bad !== undefined) return `"${bad}" is not a valid ID (letters, digits and _ only)`;
  }
  return null;
}

/** Number input text → value for the edit map (keeps bad text so it can be flagged). */
export function parseNumberInput(text: string): number | string {
  const t = text.trim();
  if (t === '') return '';
  const n = Number(t);
  return Number.isFinite(n) ? n : t;
}

/** Comma-separated ID list → array. */
export function parseIdList(text: string): string[] {
  return text
    .split(',')
    .map((s) => s.trim().replace(/^"|"$/g, ''))
    .filter(Boolean);
}

/** Display text for a default (for the reset button's tooltip). */
export function describeValue(e: WorldSettingEntry, value: unknown): string {
  if (e.kind === 'bool') return value ? 'On' : 'Off';
  if (e.kind === 'enum' && e.choices && e.choice_labels) {
    const i = e.choices.indexOf(String(value));
    if (i >= 0) return e.choice_labels[i];
  }
  if (Array.isArray(value)) return value.length ? value.join(', ') : 'none';
  if (value === '' || value === null || value === undefined) return 'blank';
  return `${value}${e.unit && e.unit !== '×' ? ` ${e.unit}` : e.unit}`;
}

export interface FilterOptions {
  query: string;
  group: 'all' | WorldSettingGroup;
  changedOnly: boolean;
}

/** Settings matching the search box, group and "changed only" toggle. */
export function filterEntries(
  entries: WorldSettingEntry[],
  edits: Record<string, unknown>,
  opts: FilterOptions,
): WorldSettingEntry[] {
  const q = opts.query.trim().toLowerCase();
  return entries.filter(
    (e) =>
      (opts.group === 'all' || e.group === opts.group) &&
      (!opts.changedOnly || differsFromDefault(e, edits) || e.key in edits || e.unknown) &&
      (!q ||
        e.key.toLowerCase().includes(q) ||
        e.label.toLowerCase().includes(q) ||
        e.description.toLowerCase().includes(q)),
  );
}
