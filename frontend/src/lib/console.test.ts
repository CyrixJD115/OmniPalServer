import test from 'node:test';
import assert from 'node:assert/strict';
import { createConsoleFeed, collapseRuns, matchesQuery, type FeedLine } from './console.ts';

test('a reader keeps the exact filtered snapshot when the live buffer rolls over', async () => {
  const store = createConsoleFeed(3);
  let lines: FeedLine[] = [];
  const unsubscribe = store.subscribe(value => { lines = value; });
  for (const text of ['[INFO] A', '[WARN] B', '[WARN] B']) store.push(text);
  await Promise.resolve();
  const snapshot = lines;
  for (let i = 0; i < 20; i++) store.push(String(i));
  await Promise.resolve();
  assert.deepEqual(lines.map(line => line.text), ['17', '18', '19']);
  assert.equal(lines.at(-1)!.id - snapshot.at(-1)!.id, 20);
  const runs = collapseRuns(snapshot.filter(line => matchesQuery(line.text, 'warn', false)));
  assert.equal(runs.length, 1);
  assert.equal(runs[0].count, 2);
  store.push('discard');
  store.clear();
  await Promise.resolve();
  assert.deepEqual(lines, []);
  unsubscribe();
});
