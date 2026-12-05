/**
 * Unit tests for the World Settings page helpers (frontend/src/lib/worldsettings.ts).
 *
 *   npm test
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  sameValue, differsFromDefault, validate, parseNumberInput, parseIdList, describeValue, filterEntries,
} from './worldsettings.ts';
import type { WorldSettingEntry } from '../types/index.ts';

function entry(over: Partial<WorldSettingEntry>): WorldSettingEntry {
  return {
    key: 'ExpRate', kind: 'float', group: 'rates', label: 'XP gain', description: 'Experience earned.',
    default: '1', default_value: 1, modified: false, unit: '×', perf: false, secret: false, unknown: false, resettable: true,
    choice_labels: null, raw: '1.000000', value: 1, min: 0, max: null, choices: null, managed: false,
    ...over,
  };
}

test('sameValue compares numbers, lists and scalars', () => {
  assert.ok(sameValue(1, 1.0000000001));
  assert.ok(sameValue(['Steam', 'PS5'], ['Steam', 'PS5']));
  assert.ok(!sameValue(['Steam'], ['Steam', 'PS5']));
  assert.ok(!sameValue(true, false));
});

test('differsFromDefault follows unsaved edits', () => {
  const e = entry({ value: 2 });
  assert.ok(differsFromDefault(e, {}));
  assert.ok(!differsFromDefault(e, { ExpRate: 1 }));
  assert.ok(!differsFromDefault(entry({ unknown: true, default_value: null }), {}));
  assert.ok(!differsFromDefault(entry({ value: 2, resettable: false }), {}), 'managed/identity keys never count');
});

test('validate enforces numbers, documented limits and list rules', () => {
  const workers = entry({ key: 'BaseCampWorkerMaxNum', kind: 'int', min: 1, max: 50, unit: '' });
  assert.equal(validate(workers, 50), null);
  assert.match(validate(workers, 51) ?? '', /Maximum is 50/);
  assert.match(validate(workers, 2.5) ?? '', /Whole/);
  assert.match(validate(workers, '') ?? '', /number/);
  assert.match(validate(entry({}), -1) ?? '', /Minimum is 0/);
  assert.equal(validate(entry({}), 99), null, 'no invented ceiling on multipliers');
  const platforms = entry({ key: 'CrossplayPlatforms', kind: 'list', choices: ['Steam', 'Xbox'], min: null });
  assert.match(validate(platforms, []) ?? '', /at least one/);
  const deny = entry({ key: 'DenyTechnologyList', kind: 'list', min: null });
  assert.equal(validate(deny, ['PALBOX', 'Repair_Bench2']), null);
  assert.match(validate(deny, ['bad id']) ?? '', /not a valid ID/);
});

test('input parsing', () => {
  assert.equal(parseNumberInput(' 2.5 '), 2.5);
  assert.equal(parseNumberInput(''), '');
  assert.equal(parseNumberInput('abc'), 'abc');
  assert.deepEqual(parseIdList('"PALBOX", RepairBench, ,'), ['PALBOX', 'RepairBench']);
});

test('describeValue reads friendly', () => {
  assert.equal(describeValue(entry({ kind: 'bool' }), true), 'On');
  const death = entry({ kind: 'enum', choices: ['None', 'Item'], choice_labels: ['Drop nothing', 'Drop items'] });
  assert.equal(describeValue(death, 'Item'), 'Drop items');
  assert.equal(describeValue(entry({ unit: 'h' }), 72), '72 h');
  assert.equal(describeValue(entry({}), 1), '1×');
});

test('filterEntries searches labels, keys and descriptions', () => {
  const list = [
    entry({}),
    entry({ key: 'BaseCampWorkerMaxNum', label: 'Pals working per base', group: 'performance', value: 30, default_value: 15 }),
  ];
  const base = { query: '', group: 'all' as const, changedOnly: false };
  assert.equal(filterEntries(list, {}, { ...base, query: 'working' }).length, 1);
  assert.equal(filterEntries(list, {}, { ...base, query: 'exprate' }).length, 1);
  assert.equal(filterEntries(list, {}, { ...base, group: 'rates' }).length, 1);
  assert.deepEqual(filterEntries(list, {}, { ...base, changedOnly: true }).map((e) => e.key), ['BaseCampWorkerMaxNum']);
});
