import { writable, derived, get } from 'svelte/store';
import { confirmDiscardDrafts } from '$lib/drafts';
import { api, setInstance } from '$lib/api/client';
import { persisted } from '$lib/persisted';
import { fallbackInstanceId } from '$lib/instanceScope';
import { currentUser } from '$stores/auth';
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

/** What the signed-in account may do on the ACTIVE instance. The server
 *  computes it per instance, so owning an instance or being shared on it
 *  counts even when the global role does not list the permission — a plain
 *  "user" who owns a server can edit its backup schedule and restart it.
 *  Falls back to the global list while no instance is selected. */
export const activePermissions = derived(
  [activeInstance, currentUser],
  ([instance, user]) => instance?.permissions ?? user?.permissions ?? [],
);

/** Whether the account may do something on the active instance. */
export function canOnActiveInstance(permissions: string[], permission: string): boolean {
  return permissions.includes(permission);
}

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

let revision = 0;
let hostRevision = 0;

export function clearRegistry() {
  revision++;
  hostRevision++;
  instances.set([]);
  hostInfo.set(null);
  setInstance('');
}

export async function loadInstances(): Promise<Instance[]> {
  const mine = ++revision;
  const list = await api.listInstances();
  if (mine !== revision) return get(instances);
  publishInstances(list);
  const scope = fallbackInstanceId(get(activeInstanceId), list);
  if (scope !== get(activeInstanceId)) activeInstanceId.set(scope);
  setInstance(scope);
  return list;
}

export async function loadHost(): Promise<void> {
  const mine = ++hostRevision;
  try {
    const host = await api.getHost();
    if (mine === hostRevision) hostInfo.set(host);
  } catch {
    if (mine === hostRevision) hostInfo.set(null);
  }
}

/**
 * Switch the panel-wide active instance. WebSockets are torn down so pages
 * reconnect against the new instance as they resubscribe.
 */
export function switchInstance(id: string) {
  if (get(activeInstanceId) === id) return true;
  if (!confirmDiscardDrafts()) return false;
  setInstance(id);
  activeInstanceId.set(id);
  return true;
}

/** Refresh statuses in the list and reconcile deleted or newly-created instances. */
export async function refreshInstances(): Promise<void> {
  // Background tabs skip the poll; the next visible tick catches up. Every
  // forgotten tab used to keep hitting the panel every few seconds.
  if (typeof document !== 'undefined' && document.hidden) return;
  try {
    await loadInstances();
  } catch {
    /* keep the last known list */
  }
}
