// Run `cargo xtask site` first, then `node site/js/engine.check.mjs`.
// Loads the real site/gen/effects.wasm through engine.js and checks that it renders the frames
// the native tests of crates/effects-wasm saved (golden files), byte for byte; and that no preset of the library is ever
// an unlit board on its card.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { loadEngine } from './engine.js';
import { createLive } from './live.js';
import { studyPreset } from './showcase.js';
import { barJoins, isSpaceSlot } from './space-bar.js';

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

// A preset made on a split-space board, previewed on a generic board: with the layout it was made on, its painted
// keys are fitted to the board shown (the app's key mapping); without it only the keys of the same name light.
{
  const source = await read(new URL('site/gen/layouts/wooting/60he-v2-ansi-split.json', root));
  const target = await read(new URL('site/gen/layouts/generic/ansi-full.json', root));
  const ids = JSON.parse(target).keys.map((k) => k.id);
  const paint = JSON.stringify({ schema: 2, kind: 'profile', name: 'x', brightness: 1, layout: { id: 'wooting/60he-v2-ansi-split', name: 'x' }, layers: [{ effect: { type: 'paint', keys: { SpaceLeft: '#ff0000', SpaceRight: '#00ff00', Fn: '#0000ff', KeyW: '#ffffff' } } }] });
  const lit = (frame, id) => Array.from(frame.subarray(ids.indexOf(id) * 3, ids.indexOf(id) * 3 + 3)).join(',');
  const plain = engine.preview(paint, target);
  const before = plain.render(1100);
  assert.equal(lit(before, 'Space'), '0,0,0', 'by name only, the split halves light no Space');
  assert.equal(lit(before, 'KeyW'), '255,255,255');
  plain.free();
  const fitted = engine.preview(paint, target, source);
  const after = fitted.render(1100);
  assert.notEqual(lit(after, 'Space'), '0,0,0', 'Space takes the colour of the half under it');
  assert.equal(lit(after, 'ControlRight'), '0,0,255', 'Fn lands on the key in its spot');
  assert.equal(lit(after, 'KeyW'), '255,255,255');
  fitted.free();
  assert.throws(() => engine.preview(paint, target, '{}'), Error);
  console.log('fitted: split Space and Fn light the keys in their spot');
}

// The space bar is one cap: on every board that splits it, whatever numbers its lights have, they join each other.
{
  const layouts = new URL('site/gen/layouts/', root);
  const { layouts: list } = JSON.parse(await read(new URL('index.json', layouts)));
  let split = 0;
  for (const { id } of list) {
    const board = JSON.parse(await read(new URL(`${id}.json`, layouts)));
    const joins = barJoins(board);
    const bar = joins.filter((_, i) => isSpaceSlot(board.keys[i].id));
    assert.deepEqual(joins.filter((_, i) => !isSpaceSlot(board.keys[i].id)).flat().filter(Boolean), [], `${id}: only the bar joins`);
    if (!bar.length) continue;
    split++;
    assert.deepEqual(bar, bar.map((_, i) => [i > 0, i < bar.length - 1]), `${id}: the bar has no gap`);
  }
  assert.ok(split > 0, 'no board with a split space bar');
  console.log(`space bar: ${split} boards draw it in one piece`);
}

// A moving layer under a reactive one does not change which keys the page presses for it.
{
  const layoutText = await read(new URL('site/gen/layouts/generic/ansi-full.json', root));
  const fade = { effect: { type: 'fade', colors: ['#ffffff', '#ff0000'] } };
  const wave = { effect: { type: 'wave', colors: ['#000030', '#300000'] }, brightness: 0.4 };
  const script = (layers) => {
    const text = JSON.stringify({ schema: 2, kind: 'profile', name: 'x', brightness: 1, layers });
    return studyPreset(() => engine.preview(text, layoutText), JSON.parse(layoutText), text).script.events.length;
  };
  assert.equal(script([fade, wave]), script([fade]), 'a fade over a wave is swept like a fade alone');
  console.log('stacks: a base layer does not change the presses');
}

// Every preset of the library as a card plays it, for 12 s at 30 frames a second. In Lampkey's own, some keys are lit
// in every frame; a shared preset need not stand on a base layer, so it may go dark.
{
  const layoutText = await read(new URL('site/gen/layouts/generic/ansi-full.json', root));
  const { presets } = JSON.parse(await read(new URL('site/gen/presets/index.json', root)));
  const realNow = performance.now;
  let now = 0;
  performance.now = () => now;
  for (const { id, author } of presets) {
    const text = await read(new URL(`site/gen/presets/${id}.json`, root));
    const live = createLive({ engine, text, layout: JSON.parse(layoutText), layoutText });
    for (const end = now + 12000; now < end; now += 33) {
      const rgb = live.frame(33);
      let lit = 0;
      for (let i = 0; i < rgb.length; i += 3) if (Math.max(rgb[i], rgb[i + 1], rgb[i + 2]) > 20) lit++;
      assert.ok(author !== 'Lampkey' || lit >= 3, `${id}: ${lit} keys lit ${Math.round(now)} ms into the check`);
    }
    live.free();
  }
  performance.now = realNow;
  console.log(`cards: ${presets.length} presets are never dark`);
}

console.log('OK');
