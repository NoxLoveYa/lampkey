// The effects section: the seven effects of the engine as one big list. The picked one plays on the board with the picked
// colours and speed; with Paint the visitor colours the keys by hand. Every change is a new one-layer profile.

import { motion } from '../motion.js';
import { createStage } from '../scene/stage.js';

const $ = (s) => document.querySelector(s);
const PAINT_START = { KeyW: 0, KeyA: 0, KeyS: 0, KeyD: 0, Escape: 1, ArrowUp: 2, ArrowDown: 2, ArrowLeft: 2, ArrowRight: 2 };
const PAINT_BASE = '#0c1f5c';
// `speed`: the effect has one. `colors`: how many colours of the set it uses.
const EFFECTS = {
  paint: { text: 'Colour WASD, the arrows or any key you choose. Pick a colour, then click or type the keys.' },
  ripple: { text: 'Every press sends a ring across the board, through your colours in order.', speed: 1.4, colors: 3 },
  fade: { text: 'A pressed key lights up, stays lit while you hold it and fades when you let go.', speed: 0.8, colors: 3 },
  wave: { text: 'Your colours sweep across the board as one looping gradient.', speed: 0.8, colors: 3 },
  spectrum: { text: 'Every key shows the same colour, and the colour moves through your set.', speed: 1, colors: 3 },
  breathing: { text: 'One breath of light per colour, with a fade through dark in between.', speed: 1, colors: 3 },
  static: { text: 'One colour on every key, or a still gradient from the first colour to the last.', colors: 3 },
};
const SETS = [
  ['#2fe6ff', '#2f6bff', '#a04dff'],
  ['#ffd23f', '#ff7a1f', '#ff2f5e'],
  ['#e8ff5a', '#1fe08a', '#0aa3c2'],
  ['#ffffff', '#ff8fc7', '#ff2f8e'],
];

export async function effects(engine) {
  const form = $('#effects-form');
  const text = $('#effects-text');
  const sets = $('#effects-sets');
  const speed = $('#effects-speed');
  const painted = new Map(Object.entries(PAINT_START).map(([key, i]) => [key, SETS[1][i]]));
  let effect = 'ripple';
  let set = 1;

  const layersOf = () => {
    const e = EFFECTS[effect];
    if (effect === 'paint') {
      return [{ name: 'Paint', effect: { type: 'paint', keys: Object.fromEntries(painted) } }, { name: 'Base', effect: { type: 'static', colors: [PAINT_BASE] } }];
    }
    return [{ name: effect, effect: { type: effect, colors: SETS[set], ...(e.speed ? { speed: e.speed * (Number(speed.value) / 100) } : {}) } }];
  };

  const brushes = document.querySelectorAll('#effects-brush input');
  const brush = () => SETS[set][[...brushes].findIndex((b) => b.checked)] ?? SETS[set][0];
  const stage = await createStage({
    engine, canvas: $('#effects-board'), layoutId: innerWidth < 760 ? 'generic/ansi-60' : 'generic/ansi-75', ghost: true, travel: 12, sway: 3,
    view: (narrow) => ({ yaw: 0, pitch: narrow ? 58 : 50, fov: 24, fit: 0.96, maxH: 0.96, anchor: [0, 0] }),
    onKey: (id, down) => {
      if (effect !== 'paint') return false;
      if (down) {
        if (painted.get(id) === brush()) painted.delete(id);
        else painted.set(id, brush());
        apply();
      }
      return true;
    },
  });
  const apply = () => {
    stage.player.setPreset(JSON.stringify({ schema: 2, kind: 'profile', name: effect, brightness: 1, layers: layersOf() }), stage.player.time);
    if (motion.paused) stage.follow(); // a still picture that shows the effect
  };

  function show() {
    const e = EFFECTS[effect];
    text.textContent = e.text;
    form.dataset.effect = effect;
    speed.disabled = !e.speed;
    $('#effects-speed-row').hidden = !e.speed;
    $('#effects-brush').hidden = effect !== 'paint';
    brushes.forEach((b, i) => b.style.setProperty('--c', SETS[set][i]));
    apply();
  }

  form.addEventListener('submit', (e) => e.preventDefault());
  form.addEventListener('change', (e) => {
    if (e.target.name === 'effect') effect = e.target.value;
    if (e.target.name === 'set') set = Number(e.target.value);
    show();
  });
  speed.addEventListener('input', apply);
  sets.querySelectorAll('input').forEach((input, i) => input.style.setProperty('--c', `linear-gradient(90deg, ${SETS[i].join(', ')})`));
  show();
  stage.follow();
}
