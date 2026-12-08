/**
 * Unit tests for keyed-list helpers (`frontend/src/lib/keys.ts`), run with
 * Node's built-in test runner:
 *
 *   npm test
 *
 * Svelte abandons the render with `each_key_duplicate` when two items share
 * a key — a settings page once failed to open because a time-zone list
 * appended the browser's zone to a list that already had it.
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { unique, uniqueKeys } from './keys.ts';

test('unique keeps the first occurrence and its place', () => {
  assert.deepEqual(unique(['UTC', 'Europe/Berlin', 'UTC', 'Asia/Tokyo', 'Europe/Berlin']), [
    'UTC',
    'Europe/Berlin',
    'Asia/Tokyo',
  ]);
  assert.deepEqual(unique([]), []);
});

test('a browser zone already in the common list is listed once', () => {
  // The exact case that broke Settings ▸ Server.
  const common = ['UTC', 'America/New_York', 'Europe/London'];
  assert.equal(unique([...common, 'America/New_York']).length, 3);
  // A zone outside the list is still offered.
  assert.deepEqual(unique([...common, 'Asia/Seoul']), [...common, 'Asia/Seoul']);
});

test('distinct present identities are their own keys', () => {
  const rows = [{ id: 'steam_1' }, { id: 'steam_2' }];
  assert.deepEqual(uniqueKeys(rows, (r) => r.id), ['steam_1', 'steam_2']);
  // The same list always yields the same keys, so open rows stay open.
  assert.deepEqual(uniqueKeys(rows, (r) => r.id), uniqueKeys(rows, (r) => r.id));
});

test('repeated and empty identities still get distinct keys', () => {
  // Players the mod lists without an id, and two with the same name.
  const rows = [
    { id: '', name: '' },
    { id: '', name: '' },
    { id: 'steam_1', name: 'Alex' },
    { id: 'steam_1', name: 'Alex' },
  ];
  const keys = uniqueKeys(rows, (r) => `${r.id}:${r.name}`);
  assert.equal(keys.length, rows.length);
  assert.equal(new Set(keys).size, keys.length, 'every key is distinct');
  assert.deepEqual(uniqueKeys<{ id: string }>([], (r) => r.id), []);
});

test('an identity that looks like an indexed key cannot collide with one', () => {
  // With a duplicate present every key is indexed, so this literal string
  // is just another base — not a twin of the first row's key.
  const rows = [{ id: 'steam_1' }, { id: 'steam_1' }, { id: '0\u0000steam_1' }];
  const keys = uniqueKeys(rows, (r) => r.id);
  assert.equal(new Set(keys).size, 3);
});
