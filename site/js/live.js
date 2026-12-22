// One preset playing, without a board of its own: the engine preview, its clock, the presses a reactive preset gets while
// nobody types, and the visitor's keys. Its owner (card-hub.js, presets/shelf.js) asks for frames and draws them.
// It starts on the picture that shows what the preset does (showcase.js), and rests on it when paused.
// A card has to show the effect at any moment, so the clock runs over the dark part of a breath; the detail plays every moment.

import { createGhost, light, openAt, studyPreset } from './showcase.js';
import { isSpaceSlot } from './space-bar.js';

const QUIET = 5000; // ms without a key of the visitor's before the page presses keys again
const LEFT = 700; // and this long after the visitor has gone
const DARK = 0.15; // of the brightest light: under it a preset that plays by itself is dark
const SKIP_STEP = 40; // ms
const SKIP_MOST = 4000;
const STILL_STEP = 90; // ms a paused preset moves on for a key press, so that the press shows

/** Key index of each event.code. A split space bar has the slots Space.1..5 and no Space: the first slot stands for the bar. */
export function keyIndex(layout) {
  const index = new Map(layout.keys.map((k, i) => [k.id, i]));
  const slot = layout.keys.findIndex((k) => isSpaceSlot(k.id));
  if (slot >= 0 && !index.has('Space')) index.set('Space', slot);
  return index;
}

/** `text`: the preset file; `source`: the layout file it was made on, or null. Throws when the engine refuses the preset. */
export function createLive({ engine, text, layout, layoutText, source = null }) {
  const fresh = () => engine.preview(text, layoutText, source);
  const study = studyPreset(fresh, layout, text, source);
  const bar = layout.keys.flatMap((k, i) => (isSpaceSlot(k.id) ? [i] : []));
  const capsOf = (key) => (bar.includes(key) ? bar : [key]); // the five slots of a space bar sink together
  const down = new Set(); // the keys the visitor holds
  const goal = new Uint8Array(layout.keys.length);
  const pressed = new Float32Array(layout.keys.length);
  let preview = null;
  let ghost = null;
  let at = 0;
  let t0 = 0;
  let lastUser = 0;

  function send(key, isDown) {
    for (const cap of capsOf(key)) goal[cap] = isDown ? 1 : 0;
    try {
      preview.press(key, isDown);
    } catch {
      /* the engine restarted: the next frame makes a new preview */
    }
  }

  function free() {
    try {
      if (preview) preview.free();
    } catch {
      /* the engine restarted: nothing to give back */
    }
    preview = null;
  }

  /** A new preview, standing on its still picture. */
  function open() {
    free();
    preview = openAt(fresh, study);
    down.clear();
    goal.fill(0);
    pressed.fill(0);
    at = study.at;
    t0 = performance.now() - at;
    lastUser = -1e9;
    ghost = study.script && createGhost(study.script, (key, isDown) => {
      if (isDown && down.has(key)) return false; // a key the visitor holds is theirs to let go of
      send(key, isDown);
      return true;
    });
    if (ghost) ghost.begin(at);
  }

  /** Moves the clock on to the next moment with light. */
  function skipDark(rgb) {
    let ahead = 0;
    while (light(rgb) < study.best * DARK && ahead < SKIP_MOST) {
      ahead += SKIP_STEP;
      rgb = preview.render(at + ahead);
    }
    at += ahead;
    t0 -= ahead;
    return rgb;
  }

  open();
  return {
    reactive: !!study.script,
    /** How far each cap is pressed, 0..1. */
    pressed,
    /** The key colours now, a view that holds until the next engine call. `dt`: ms since the last frame; paused: 0. */
    frame(dt) {
      if (preview.stale) open();
      if (dt > 0) {
        at = performance.now() - t0;
        if (ghost && at - lastUser > QUIET) ghost.run(at);
      }
      goal.forEach((g, i) => { pressed[i] = dt > 0 ? Math.max(0, Math.min(1, pressed[i] + (g ? dt / 60 : -dt / 140))) : g; });
      const rgb = preview.render(at);
      return dt > 0 && !ghost ? skipDark(rgb) : rgb;
    },
    /** A key of the visitor's. The page's own presses end first: the release of one on the same key would end the visitor's. */
    press(key, isDown, paused) {
      if (down.has(key) === isDown) return;
      if (isDown && ghost) ghost.letGo();
      lastUser = at;
      if (isDown) down.add(key);
      else down.delete(key);
      send(key, isDown);
      if (paused) at += STILL_STEP;
    },
    /** The visitor has gone: their keys go up, and the page plays on soon. */
    release() {
      lastUser = Math.min(lastUser, at - QUIET + LEFT);
      for (const key of [...down]) {
        down.delete(key);
        send(key, false);
      }
    },
    /** The still picture again, clean of earlier presses. */
    rest: open,
    /** Goes on from the picture it rests on. */
    resume() {
      t0 = performance.now() - at;
      if (ghost) ghost.begin(at);
    },
    free,
  };
}
