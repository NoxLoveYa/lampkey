// Layers: one look of three layers, pulled apart. Every sheet over the board is that layer alone, rendered
// by its own engine preview at the same moment; the board under them shows what the engine makes of the whole stack.
// The rows beside it switch a layer, set its strength (`opacity` in files), and are tied to their sheet by a line.

import { motion } from '../motion.js';
import { NARROW } from '../scene/stage.js';

const $ = (s, r = document) => r.querySelector(s);
// top of the stack first, as the engine and the app order them
const LAYERS = {
  ripple: { name: 'Ripple', effect: { type: 'ripple', speed: 1.4, colors: ['#ffffff', '#ffe08a', '#ff5c4d'] } },
  keys: { name: 'WASD and Esc', effect: { type: 'paint', keys: { Escape: '#ff3b5c', KeyW: '#ffffff', KeyA: '#ffffff', KeyS: '#ffffff', KeyD: '#ffffff' } } },
  wave: { name: 'Wave', effect: { type: 'wave', speed: 0.7, direction: 'right', colors: ['#ffb347', '#ff6f91', '#8e6bff'] } },
};
const ORDER = Object.keys(LAYERS);
const FIRST = 1.5; // key units: the lowest sheet over the board, pulled apart
const GAP = 1.6;
const FLAT = 0.4; // where the sheets lie when stacked
const LIFT = 90; // ms: how fast the sheets come up from the board, and lie down on it again, on a change of page

export async function layers({ engine, stage }) {
  const board = await stage;
  const section = $('#layers');
  const rows = Object.fromEntries(ORDER.map((id) => [id, $(`[data-layer="${id}"]`, section)]));
  const state = Object.fromEntries(ORDER.map((id) => [id, { on: true, opacity: 1, alpha: 0, preview: null }]));
  const apart = $('#layers-apart');
  const lines = Object.fromEntries(ORDER.map((id) => [id, $(`[data-line="${id}"]`, section)]));
  let spread = 1; // eased: 0 stacked, 1 pulled apart
  let up = 0; // eased: 0 while the page is not shown, 1 when the sheets have come up from the board
  let hover = null;
  let time = 0;

  const profile = (ids) => JSON.stringify({
    schema: 2, kind: 'profile', name: 'Layers', brightness: 1,
    layers: ids.map((id) => ({ ...LAYERS[id], opacity: state[id].opacity })),
  });
  // each sheet shows its layer at full strength: the sheet itself fades with the opacity
  const alone = (id) => JSON.stringify({ schema: 2, kind: 'profile', name: id, brightness: 1, layers: [LAYERS[id]] });

  const drop = (id) => {
    try {
      state[id].preview?.free();
    } catch {
      /* the engine restarted: nothing to give back */
    }
    state[id].preview = null;
  };
  const free = () => ORDER.forEach(drop);
  const sheetRgb = (id) => {
    const s = state[id];
    if (!s.preview || s.preview.stale || time < s.at) {
      drop(id); // the clock of a preview only goes forward: a new one takes its place
      s.preview = engine.preview(alone(id), board.own.text, null);
    }
    s.at = time;
    return s.preview.render(time);
  };

  const heightOf = (i) => (FLAT + i * 0.14) * up + (FIRST - FLAT + i * GAP) * spread * up;

  const scene = board.scene({
    slot: $('.layers__stage'), ghost: true,
    view: (narrow) => ({
      yaw: narrow ? -26 : -30, pitch: narrow ? 30 : 27, fov: 24, fit: narrow ? 0.98 : 0.95, maxH: 0.97, anchor: [0, 0], top: 0.6 + (FIRST + 2 * GAP) * spread,
    }),
    // the ripple sheet answers the same keys as the board
    onPress: (key, down) => { if (state.ripple.preview && !state.ripple.preview.stale) state.ripple.preview.press(key, down); },
    before: (gl, dt, t) => {
      time = t;
      const ease = (ms) => (motion.paused ? 1 : 1 - Math.exp(-dt / ms));
      spread += ((apart.checked ? 1 : 0) - spread) * ease(170);
      up += ((scene.shown ? 1 : 0) - up) * ease(LIFT);
      for (const id of ORDER) {
        const s = state[id];
        s.alpha += ((s.on ? 0.25 + 0.75 * s.opacity : 0) - s.alpha) * ease(170);
      }
      if (gl && innerWidth >= NARROW) tie(gl);
      else for (const id of ORDER) lines[id].style.opacity = '0'; // no sheets to tie to
    },
    sheets: (shown) => {
      if (!shown && up < 0.03) {
        free();
        return [];
      }
      return ORDER.toReversed().map((id, i) => ({
        // read when the sheet is drawn: a render ends the life of the frame before it
        get rgb() { return sheetRgb(id); },
        y: heightOf(i),
        alpha: state[id].alpha * Math.min(1, 0.1 + spread * 1.2) * Math.min(1, up * 1.6),
        hi: hover === id ? 1 : 0,
      }));
    },
    drop: () => {
      up = 0;
      free();
    },
  });
  // A line from the right corner of each sheet to its row.
  function tie(gl) {
    const [w, d] = gl.size;
    const home = section.getBoundingClientRect();
    if (!home.width) return; // the page is gone, the last of its sheets are not
    ORDER.toReversed().forEach((id, i) => {
      const [x, y] = gl.pointOf(w / 2 + 0.35, heightOf(i), d / 2 - 1);
      const to = rows[id].getBoundingClientRect();
      const dx = to.left - x;
      const dy = to.top + to.height / 2 - y;
      lines[id].style.transform = `translate(${x - home.left}px, ${y - home.top}px) rotate(${Math.atan2(dy, dx)}rad) scaleX(${Math.max(0, Math.hypot(dx, dy)) / 100})`;
      lines[id].style.opacity = String((state[id].on ? 0.85 : 0.2) * spread * Math.max(0, up * 2 - 1));
    });
  }

  const apply = () => scene.set(profile(ORDER.filter((id) => state[id].on)));
  for (const id of ORDER) {
    const sw = $('input[role="switch"]', rows[id]);
    const range = $('input[type="range"]', rows[id]);
    // the row is the truth, also for what was done to it while the engine was on its way
    const read = () => {
      state[id].on = sw.checked;
      state[id].opacity = Number(range.value) / 100;
      rows[id].toggleAttribute('data-off', !sw.checked);
      range.disabled = !sw.checked;
    };
    const change = () => {
      read();
      apply();
    };
    sw.addEventListener('change', change);
    range.addEventListener('input', change);
    read();
    rows[id].addEventListener('pointerenter', () => { hover = id; });
    rows[id].addEventListener('pointerleave', () => { hover = null; });
  }
  apart.addEventListener('change', () => board.player.repaint());
  apply();
  return { enter: (how) => scene.show(how), prepare: scene.study };
}
