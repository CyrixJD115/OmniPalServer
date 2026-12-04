/**
 * Scope reconciliation for the persisted active-instance selection.
 *
 * Kept pure (no svelte stores, no API client) so the boot path and the unit
 * test exercise the exact same rule: a browser that kept pointing at an
 * instance that was renamed or deleted elsewhere must land on a scope that
 * still exists, not have every request 404 under it.
 */

/** The id the client should operate on given the persisted selection and the
 * instances the server actually has: keep the selection when it still exists,
 * otherwise the first listed instance, then '' when nothing is known at all
 * (empty or unloadable list) — the panel operates on no instance and shows
 * its create-first empty states. A persisted 'default' from pre-empty-registry
 * builds falls out naturally: it is simply a selection that no longer exists. */
export function fallbackInstanceId(persisted: string, list: Array<{ id: string }>): string {
  if (list.some((i) => i.id === persisted)) return persisted;
  return list[0]?.id ?? '';
}
