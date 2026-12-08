/**
 * Keys for keyed `{#each}` blocks. Svelte throws `each_key_duplicate` and
 * abandons the whole render when two items share a key, so any list built
 * from data the panel does not control gets its keys from here.
 *
 * Pure on purpose — no svelte stores or API client — so the tests run with
 * Node's test runner (`npm test`).
 */

/** The list without repeated values, first occurrence keeping its place. */
export function unique<T>(items: readonly T[]): T[] {
  return [...new Set(items)];
}

/**
 * One distinct key per item, in list order. When every identity is present
 * and occurs once, the identity itself is the key, so rows keep their state
 * across refreshes. Otherwise (a repeated or empty identity) every key gets
 * its index: because all of them carry a distinct index, none can collide
 * with another — not even with an identity that happens to look like one.
 */
export function uniqueKeys<B>(items: readonly B[], identity: (item: B) => string): string[] {
  const bases = items.map(identity);
  const counts = new Map<string, number>();
  for (const base of bases) counts.set(base, (counts.get(base) ?? 0) + 1);
  if (bases.every((base) => base !== '' && counts.get(base) === 1)) return bases;
  return bases.map((base, index) => `${index}\u0000${base}`);
}
