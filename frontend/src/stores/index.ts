import { writable, derived } from 'svelte/store';
import type { ServerStatus, Metrics, ErrorStat } from '$types/index';
import { createConsoleFeed } from '$lib/console';

export const emptyStatus = (): ServerStatus => ({
  status: 'stopped',
  pid: null,
  uptime: 0,
  build_id: null,
  container: '',
  crash_count: 0,
  auto_restart: true,
});

export const serverStatus = writable<ServerStatus>(emptyStatus());

// Capped at 2000 lines with stable per-line keys and rAF batching — see
// createConsoleFeed for why the cap no longer stalls the page.
export const consoleLines = createConsoleFeed(2000);
export const metrics = writable<Metrics | null>(null);
export const errorStats = writable<ErrorStat[]>([]);

/** World confirmed ready. False while a restart or a start is on its way. */
export const isServerRunning = derived(serverStatus, ($s) => $s.status === 'running');
/** A container is up (booting, running, stopping or restarting), or a game
 *  update is on its way to starting one. */
export const isServerUp = derived(serverStatus, ($s) =>
  $s.status === 'running' || $s.status === 'starting' || $s.status === 'restarting' || $s.status === 'updating' || $s.status === 'stopping',
);

/** Who a stop or restart disconnects, for button hints and toasts. */
export function playersHint(count: number | null | undefined): string {
  if (!count) return '';
  return count === 1 ? '1 player online will be disconnected' : `${count} players online will be disconnected`;
}
