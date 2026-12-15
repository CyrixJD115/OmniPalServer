/**
 * Presentation helpers for the instances page: memory/uptime formatting,
 * deployment badge styling, limit-enforcement notes, and the memory usage
 * bar percentage.
 */
import type { Instance } from '$types/index';

export function statusBadge(status: string): string {
  if (status === 'running') return 'text-success-400 border-success-500/40 bg-success-500/10';
  if (status === 'starting' || status === 'stopping') return 'text-warning-400 border-warning-500/40 bg-warning-500/10';
  if (status === 'restarting' || status === 'updating') return 'text-primary-300 border-primary-500/40 bg-primary-500/10';
  if (status === 'crashed') return 'text-error-400 border-error-500/40 bg-error-500/10';
  return 'text-surface-300 border-surface-500/40 bg-surface-600/20';
}

export function enforcementNote(): string {
  return 'Limits enforced by the container runtime (hard cgroup limits; OOM kills the container).';
}

export function memBar(i: Instance): number {
  const limit = i.resources.memory_mb;
  if (!limit || !i.usage) return 0;
  return Math.min(100, (i.usage.memory_mb / limit) * 100);
}

export function fmtMb(n: number): string {
  return n >= 1024 ? `${(n / 1024).toFixed(1)} GB` : `${Math.round(n)} MB`;
}

export function fmtUptime(s: number): string {
  if (!s) return '—';
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
  return h > 0 ? `${h}h ${m}m` : `${m}m`;
}
