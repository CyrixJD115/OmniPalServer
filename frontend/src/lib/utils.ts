import { clsx, type ClassValue } from 'clsx';
import { twMerge } from 'tailwind-merge';

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

export function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB'];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return `${parseFloat((bytes / Math.pow(k, i)).toFixed(1))} ${sizes[i]}`;
}

export function formatUptime(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.floor(seconds % 60);
  return `${h.toString().padStart(2, '0')}:${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
}

/** Numbers are unix seconds (file times, seen timestamps); strings are ISO. */
function toMs(at: string | number): number {
  return typeof at === 'number' ? at * 1000 : new Date(at).getTime();
}

function agoMs(ms: number, now: number): string {
  const mins = Math.round((now - ms) / 60_000);
  if (mins < 1) return 'just now';
  if (mins < 60) return `${mins} min ago`;
  if (mins < 1440) return `${Math.round(mins / 60)} h ago`;
  if (mins < 10080) return `${Math.round(mins / 1440)} d ago`;
  return new Date(ms).toLocaleDateString();
}

function untilMs(ms: number, now: number): string {
  const mins = Math.round((ms - now) / 60_000);
  if (mins <= 0) return 'due now';
  if (mins < 60) return `in ${mins} min`;
  if (mins < 1440) return `in ${Math.round(mins / 60)} h`;
  return `in ${Math.round(mins / 1440)} d`;
}

/** "just now" / "5 min ago" / "3 h ago", or the date beyond a week. */
export function ago(at: string | number, now = Date.now()): string {
  return agoMs(toMs(at), now);
}

/** "due now" / "in 5 min" / "in 3 h" for a moment still ahead. */
export function until(at: string | number, now = Date.now()): string {
  return untilMs(toMs(at), now);
}

/** A full local stamp with its relative time: "09/12/2026, 16:00 (in 3 h)". */
export function relStamp(at: string | number | null | undefined, now = Date.now()): string {
  if (!at) return '—';
  const ms = toMs(at);
  if (Number.isNaN(ms)) return String(at);
  return `${new Date(ms).toLocaleString()} (${ms < now ? agoMs(ms, now) : untilMs(ms, now)})`;
}
