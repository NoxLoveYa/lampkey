// How a preset is shown while nobody touches it, with the real engine only: a reactive preset has keys pressed for it
// (a script), and a still picture is taken at a moment when the preset is lit, not at the bottom of a breath.
//
//   const study = studyPreset(make, layout, text);  // make(): a new engine preview of the preset; text: its file
//   const preview = openAt(make, study);            // a new preview whose clock stands at study.at, its picture lit
//   const ghost = createGhost(study.script, press); // goes on pressing from there; null script: nothing to press
//
// A preset gets the same script each time on the same layout, so its still picture is always the same picture; which place
// of the board it starts at follows from its file, so that cards side by side do not play in step. So it is studied once.

import { isSpaceSlot } from './space-bar.js';

const HOLD = 140; // ms a key stays down
const STEP = 50; // ms between two looks at a preset
const SPAN = 6000; // ms looked at: longer than one slow breath
const GHOST_SPAN = 2600;
const NEAR_BEST = 0.97; // the first moment this close to the brightest one is the still

// Where the single presses fall, as parts of the board's width and height, and the time between them.
const DROPS = [[0.24, 0.62], [0.74, 0.4], [0.4, 0.95], [0.9, 0.7], [0.12, 0.3], [0.56, 0.55]];
const DROP_EVERY = 640;
// A hand that slides over the keys: sweeps along bent lines.
const SWEEP_STEP = 52; // ms from key to key
const SWEEP_PAUSE = 240;
const SWEEPS = [
  { from: 0.02, to: 0.98, mid: 0.52, bend: 0.3 }, { from: 0.98, to: 0.02, mid: 0.6, bend: -0.26 },
  { from: 0.05, to: 0.7, mid: 0.7, bend: 0.12 }, { from: 0.62, to: 0.04, mid: 0.45, bend: 0.32 },
];

/** The key under a point of the board, or the nearest one. All slots of a split space bar count as the first. */
function keyNear(layout, u, v) {
  const [x, y] = [u * layout.size[0], v * layout.size[1]];
  let best = 0;
  let least = Infinity;
  layout.keys.forEach(({ rect: [kx, ky, w, h] }, i) => {
    const d = Math.hypot(x - kx - w / 2, (y - ky - h / 2) * 1.5) - w / 2;
    if (d < least) { least = d; best = i; }
  });
  return isSpaceSlot(layout.keys[best].id) ? layout.keys.findIndex((k) => isSpaceSlot(k.id)) : best;
}

function sweep(layout, { from, to, mid, bend }) {
  const keys = [];
  for (let k = 0; k <= 60; k++) {
    const u = k / 60;
    const key = keyNear(layout, from + (to - from) * u, mid + bend * Math.sin(u * Math.PI * 2));
    if (!keys.includes(key)) keys.push(key);
  }
  return keys;
}

// A visitor who types a few keys now and then: [ms after the key before, key]. The rests are about as long as a ring lives.
const TYPED = [
  [0, 'KeyL'], [230, 'KeyE'], [190, 'KeyD'], [1500, 'KeyO'], [250, 'KeyN'],
  [1350, 'Enter'], [1550, 'KeyG'], [210, 'KeyL'], [180, 'KeyO'], [260, 'KeyW'],
  [1450, 'Space'], [1300, 'KeyA'], [240, 'KeyS'], [1500, 'KeyU'], [220, 'KeyP'],
];
const TYPED_REST = 1450; // ms before it starts over

/** The script (as `studyPreset` gives one) of somebody who types a few keys now and then. */
export function typedScript(layout) {
  const presses = [];
  let t = 0;
  for (const [wait, id] of TYPED) {
    t += wait;
    const key = layout.keys.findIndex((k) => k.id === id || (id === 'Space' && isSpaceSlot(k.id)));
    if (key >= 0) presses.push([t, key]);
  }
  return round(presses, t + TYPED_REST);
}

const from = (list, n) => list.map((_, i) => list[(i + n) % list.length]);

/** The presses of one round, in order of time, and how long a round takes. `turn`: which place of the list comes first. */
function scriptFor(layout, spreads, turn) {
  const presses = [];
  let t = 0;
  if (spreads) {
    for (const [u, v] of from(DROPS, turn)) {
      presses.push([t, keyNear(layout, u, v)]);
      t += DROP_EVERY;
    }
  } else {
    for (const s of from(SWEEPS, turn)) {
      for (const key of sweep(layout, s)) {
        presses.push([t, key]);
        t += SWEEP_STEP;
      }
      t += SWEEP_PAUSE;
    }
  }
  return round(presses, t);
}

function round(presses, length) {
  const events = presses.flatMap(([at, key]) => [{ at, key, down: true }, { at: at + HOLD, key, down: false }]).sort((a, b) => a.at - b.at);
  return { events, length: Math.max(length, events.at(-1).at + 1) };
}

/** Presses the keys of `script` through `press(key, down)`, which says whether it took the press. */
export function createGhost(script, press) {
  const held = new Set();
  let base = 0;
  let next = 0;
  const letGo = () => {
    for (const key of held) press(key, false);
    held.clear();
  };
  return {
    /** Starts the script over at the clock time `t`. */
    begin(t) {
      letGo();
      base = t;
      next = 0;
    },
    run(t) {
      if (t - base > script.length * 2) this.begin(t); // the tab was away: no catching up
      for (;;) {
        if (next === script.events.length) {
          next = 0;
          base += script.length;
        }
        const e = script.events[next];
        if (base + e.at > t) return;
        next++;
        if (!e.down) {
          if (held.delete(e.key)) press(e.key, false);
        } else if (press(e.key, true)) {
          held.add(e.key);
        }
      }
    },
    /** Lets go of the keys the script holds, and of no others. */
    letGo,
  };
}

/** True when a press lights more than its own key: rings need room, a fade needs many keys. */
function spreads(make, layout) {
  const key = keyNear(layout, 0.5, 0.5);
  // the frame 320 ms in, with or without a press: against the frame before, a moving layer under it would read as a ring
  const after = (press) => {
    const preview = make();
    try {
      preview.render(0);
      if (press) preview.press(key, true);
      preview.render(20);
      if (press) preview.press(key, false);
      return preview.render(320).slice();
    } finally {
      preview.free();
    }
  };
  const still = after(false);
  const pressed = after(true);
  let changed = 0;
  for (let i = 0; i < still.length; i += 3) if (pressed[i] !== still[i] || pressed[i + 1] !== still[i + 1] || pressed[i + 2] !== still[i + 2]) changed++;
  return changed > 2;
}

/** How much light a frame gives. */
export function light(rgb) {
  let sum = 0;
  for (let i = 0; i < rgb.length; i += 3) sum += Math.max(rgb[i], rgb[i + 1], rgb[i + 2]);
  return sum;
}

/** Runs `preview` to the time `to`, with the presses of its script; `see(t, rgb)` gets every step. */
function run(preview, script, to, see) {
  const ghost = script && createGhost(script, (key, down) => { preview.press(key, down); return true; });
  for (let t = 0; t < to; t += STEP) {
    const rgb = preview.render(t);
    if (see) see(t, rgb);
    if (ghost) ghost.run(t);
  }
  if (ghost) ghost.letGo();
}

const studies = new WeakMap(); // layout -> Map of preset file + source layout -> its study

/**
 * { at, script, best }: the clock time of the preset's still picture, the presses it needs (null: none), its brightest
 * light. `source`: the layout file `make` fits the painted keys from, or null.
 */
export function studyPreset(make, layout, text, source = null) {
  const known = studies.get(layout) ?? new Map();
  studies.set(layout, known);
  const key = `${text.length}:${text}${source ?? ''}`;
  if (!known.has(key)) known.set(key, study(make, layout, text));
  return known.get(key);
}

function study(make, layout, text) {
  let turn = 0;
  for (let i = 0; i < text.length; i++) turn = (turn * 31 + text.charCodeAt(i)) % 9973;
  const first = make();
  const needsInput = first.needsInput;
  first.free();
  const script = needsInput ? scriptFor(layout, spreads(make, layout), turn) : null;
  const scout = make();
  const seen = [];
  try {
    run(scout, script, script ? GHOST_SPAN : SPAN, (t, rgb) => seen.push([t, light(rgb)]));
  } finally {
    scout.free();
  }
  const best = Math.max(...seen.map(([, l]) => l));
  return { at: seen.find(([, l]) => l >= best * NEAR_BEST)[0], script, best };
}

export function openAt(make, { at, script }) {
  const preview = make();
  run(preview, script, at, null);
  return preview;
}
