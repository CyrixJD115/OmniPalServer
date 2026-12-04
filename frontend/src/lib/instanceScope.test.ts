/**
 * Unit tests for the boot-time fallback instance selection
 * (`fallbackInstanceId`), run with Node's built-in test runner:
 *
 *   npm test
 *
 * The helper is pure on purpose — no svelte stores or API client — so these
 * run without any app bootstrap (see frontend/src/lib/instanceScope.ts).
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { fallbackInstanceId } from './instanceScope.ts';

test('keeps the persisted selection while it still exists', () => {
  const list = [{ id: 'alpha' }, { id: 'game-night' }];
  assert.equal(fallbackInstanceId('game-night', list), 'game-night');
  assert.equal(fallbackInstanceId('alpha', list), 'alpha');
});

test('falls back to the first instance when the persisted one is gone', () => {
  // The renamed/deleted-instance case: the browser kept 'old-server'.
  const list = [{ id: 'alpha' }, { id: 'other' }];
  assert.equal(fallbackInstanceId('old-server', list), 'alpha');
});

test('a stale persisted default is just a missing selection now', () => {
  // Pre-empty-registry builds persisted 'default'; it carries no privilege.
  const list = [{ id: 'first' }, { id: 'other' }];
  assert.equal(fallbackInstanceId('default', list), 'first');
  // But a REAL instance actually named 'default' still works like any other.
  assert.equal(fallbackInstanceId('default', [{ id: 'default' }]), 'default');
});

test('an empty registry scopes to none', () => {
  assert.equal(fallbackInstanceId('stale-scope', []), '');
});

test('treats an empty persisted selection like a missing one', () => {
  assert.equal(fallbackInstanceId('', [{ id: 'alpha' }]), 'alpha');
  assert.equal(fallbackInstanceId('', []), '');
});
