// Run `cargo xtask site` first, then `node site/js/engine.check.mjs`.
// Loads the real site/gen/effects.wasm through engine.js and checks that it renders the frames
// the native tests of crates/effects-wasm saved (golden files), byte for byte.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { loadEngine } from './engine.js';

const root = new URL('../../', import.meta.url);
const fixtures = new URL('crates/effects-wasm/tests/fixtures/', root);
const read = (url) => readFile(url, 'utf8');
const hex = (bytes) => Buffer.from(bytes).toString('hex');

const engine = await loadEngine(new URL('site/gen/effects.wasm', root));
const layout = await read(new URL('site/gen/layouts/wooting/two-he-iso.json', root));
const layoutKeys = JSON.parse(layout).keys.length;

for (const name of ['aurora', 'ember-ripple', 'compose']) {
  const preset = await read(new URL(`${name}.json`, fixtures));
  const [pressLine, expected] = (await read(new URL(`golden/${name}.two-he-iso.txt`, fixtures))).trim().split(/\r?\n/);
  const press = pressLine === 'press none' ? null : Number(pressLine.replace('press ', ''));

  assert.equal(engine.validate(preset), null, `${name}: valid preset`);
  const preview = engine.preview(preset, layout);
  assert.equal(preview.keyCount, layoutKeys);
  assert.equal(preview.needsInput, press !== null, `${name}: needsInput`);
  preview.render(500);
  if (press !== null) preview.press(press, true);
  const frame = preview.render(1100);
  assert.equal(frame.length, layoutKeys * 3);
  assert.equal(hex(frame), expected, `${name}: frame differs from the native golden`);
  preview.free();
  assert.throws(() => preview.render(1200), /freed/);
  console.log(`${name}: ${layoutKeys} keys match the golden frame`);
}

// Broken presets: validate says why, preview throws the same words.
for (const bad of ['{', '{"schema":2,"name":"x","brightness":3,"layers":[]}', '{"schema":9,"name":"x","brightness":1,"layers":[]}']) {
  const message = engine.validate(bad);
  assert.equal(typeof message, 'string', `validate must reject ${bad}`);
  assert.ok(message.length > 0);
  assert.throws(() => engine.preview(bad, layout), (e) => e instanceof Error && e.message === message);
}
const aurora = await read(new URL('aurora.json', fixtures));
assert.throws(() => engine.preview(aurora, '{}'), Error);

// Many create / free cycles reuse slots and buffers without trouble.
for (let i = 0; i < 50; i++) engine.preview(aurora, layout).free();

// A time too large for a Duration is clamped: it used to panic, and a panic ends the module.
{
  const p = engine.preview(aurora, layout);
  for (const t of [1e12, 1e300, Number.MAX_VALUE, Infinity, NaN, -1]) assert.equal(p.render(t).length, layoutKeys * 3);
  p.free();
}

// A restart (what a trap in the module causes) retires the old previews; the engine keeps working.
{
  const old = engine.preview(aurora, layout);
  assert.equal(old.stale, false);
  engine.restart();
  assert.equal(old.stale, true);
  assert.throws(() => old.render(0), /stale/);
  old.free();
  const fresh = engine.preview(aurora, layout);
  assert.equal(fresh.stale, false);
  assert.equal(fresh.render(500).length, layoutKeys * 3);
  fresh.free();
  assert.equal(engine.validate(aurora), null);
}

console.log('OK');
