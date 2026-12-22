import { test } from 'node:test';
import assert from 'node:assert/strict';
import { totalXp } from './progression.ts';

const table = [0, 50, 200];
const sample = (level: number, exp: number) => ({
  Meta: { Player: 'steam_1' },
  Progression: { Player: { level, exp } },
});

test('XP reads require the exact player and the correct level interval', () => {
  assert.equal(totalXp(sample(1, 0), 'steam_1', table).exp, 0);
  assert.equal(totalXp(sample(2, 199), 'steam_1', table).exp, 199);
  assert.throws(() => totalXp(sample(2, 50), 'steam_2', table));
  assert.throws(() => totalXp({}, 'steam_1', table));
  for (const exp of [49, 200, -5, NaN, 83.5]) {
    assert.throws(() => totalXp(sample(2, exp), 'steam_1', table));
  }
});
