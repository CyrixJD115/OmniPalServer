import { writable, derived, get } from 'svelte/store';
import { api, setInstance } from '$lib/api/client';
import { persisted } from '$lib/persisted';
import { fallbackInstanceId } from '$lib/instanceScope';
import { wsManager } from '$lib/websocket';
import type { Instance, HostInfo } from '$types/index';

export const instances = writable<Instance[]>([]);
export const hostInfo = writable<HostInfo | null>(null);
export const activeInstanceId = persisted<string>('omnipal.active-instance', '');

/** The instance every page currently operates on; null when the registry is
 *  empty (the panel shows create-first empty states). */
export const activeInstance = derived(
  [instances, activeInstanceId],
  ([list, id]) => list.find((i) => i.id === id) ?? list[0] ?? null,
);

/** Store emissions invalidate every consumer, so identical data must not
 *  re-set — the 8s status poll would otherwise re-render the whole panel
 *  four times a minute. Lists are tiny; a JSON compare is plenty. */
function sameInstances(a: Instance[], b: Instance[]): boolean {
  return a.length === b.length && a.every((x, i) => JSON.stringify(x) === JSON.stringify(b[i]));
}

function publishInstances(list: Instance[]) {
  const current = get(instances);
  if (!sameInstances(current, list)) instances.set(list);
}

export async function loadInstances(): Promise<Instance[]> {
  const list = await api.listInstances();
  publishInstances(list);
  const scope = fallbackInstanceId(get(activeInstanceId), list);
  if (scope !== get(activeInstanceId)) activeInstanceId.set(scope);
  setInstance(scope);
  return list;
}

export async function loadHost(): Promise<void> {
  try {
    hostInfo.set(await api.getHost());
  } catch {
    hostInfo.set(null);
  }
}

/**
 * Switch the panel-wide active instance. WebSockets are torn down so pages
 * reconnect against the new instance as they resubscribe.
 */
export function switchInstance(id: string) {
  if (get(activeInstanceId) === id) return;
  activeInstanceId.set(id);
  setInstance(id);
  wsManager.disconnectAll();
}

/** Refresh statuses in the list without disturbing the active selection. */
export async function refreshInstances(): Promise<void> {
  // Background tabs skip the poll; the next visible tick catches up. Every
  // forgotten tab used to keep hitting the panel every few seconds.
  if (typeof document !== 'undefined' && document.hidden) return;
  try {
    publishInstances(await api.listInstances());
  } catch {
    /* keep the last known list */
  }
}
