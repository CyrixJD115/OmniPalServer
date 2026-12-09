/**
 * Unit tests for the theme catalog and the custom-accent ramp, run with
 * Node's built-in test runner (npm test). The palette grid renders
 * `{#each THEMES as t (t.id)}` — a duplicate id throws `each_key_duplicate`
 * at render and blanks the whole page, so catalog uniqueness is a
 * load-bearing invariant.
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { THEMES, LIGHT_THEMES, accentRamp, ACCENT_STOPS } from './theme.ts';

test('theme ids are unique — the palette grid keys on them', () => {
  const ids = THEMES.map((t) => t.id);
  assert.equal(new Set(ids).size, ids.length, `duplicate theme ids: ${ids.join(', ')}`);
});

test('every theme carries picker copy and light palettes are catalogued', () => {
  for (const t of THEMES) {
    assert.ok(t.label, `${t.id} lacks a label`);
    assert.ok(t.hint, `${t.id} lacks a hint`);
  }
  assert.deepEqual([...LIGHT_THEMES].sort(), ['lamball', 'light']);
  // The palette files in src/themes are named after the ids (minus custom,
  // which has no file of its own).
  assert.equal(THEMES.length, 9);
  assert.ok(THEMES.some((t) => t.id === 'custom'));
});

test('accentRamp derives 11 valid RGB triplets and a contrast per stop', () => {
  const triplet = (v: string) => /^(\d{1,3} ){2}\d{1,3}$/.test(v) && v.split(' ').every((c) => +c >= 0 && +c <= 255);
  for (const hex of ['#38bdf8', '#2b87f5', '#fad939', '#e11d48', '#000000', '#ffffff']) {
    const { primary, contrast } = accentRamp(hex);
    assert.equal(primary.length, ACCENT_STOPS.length, hex);
    assert.equal(contrast.length, ACCENT_STOPS.length, hex);
    for (const v of primary) assert.ok(triplet(v), `${hex}: bad triplet ${v}`);
    for (const c of contrast) assert.ok(c === 'dark' || c === 'light', `${hex}: bad contrast ${c}`);
    // The pale end takes a dark foreground, the deep end a light one.
    assert.equal(contrast[0], 'dark', hex);
    assert.equal(contrast[10], 'light', hex);
  }
  // A mid blue reads with light text at 500; a yellow needs dark text there.
  assert.equal(accentRamp('#2563eb').contrast[5], 'light');
  assert.equal(accentRamp('#facc15').contrast[5], 'dark');
  // Invalid hex falls back instead of throwing.
  assert.doesNotThrow(() => accentRamp('not-a-color'));
  assert.deepEqual(accentRamp('nope'), accentRamp('#2b87f5'));
});
