// Home: the keyboard lies on the ground and plays the library's presets one after another. A ripple layer runs on top of
// each of them (a real layer of the engine), so any key the visitor presses always answers.

import { presetText } from '../data.js';
import { motion } from '../motion.js';

const $ = (s) => document.querySelector(s);
const FEATURED = ['effect/candy', 'effect/sunset', 'effect/pastel-cycle', 'effect/wildfire', 'effect/lagoon', 'effect/aurora'];
const EACH = 9000; // ms
const RIPPLE = { name: 'Your keys', effect: { type: 'ripple', speed: 1.6, colors: ['#ffffff', '#ffe08a', '#ff8a5c'] } };

/** The preset with the ripple layer on top, or null when the engine does not take it. */
function withRipple(engine, text) {
  try {
    const preset = JSON.parse(text);
    const profile = JSON.stringify({ schema: 2, kind: 'profile', name: String(preset.name), brightness: preset.brightness ?? 1, layers: [RIPPLE, ...preset.layers] });
    return engine.validate(profile) === null ? profile : null;
  } catch {
    return null;
  }
}

/** The presets to play: { name, text }; none when the library cannot be read. */
async function playlist(engine, library) {
  const index = await library().catch((e) => {
    console.warn(e);
    return null;
  });
  const byId = new Map((index?.presets ?? []).map((p) => [p.id, p]));
  const wanted = FEATURED.filter((id) => byId.has(id));
  const entries = (wanted.length ? wanted : [...byId.keys()].slice(0, 6)).map((id) => byId.get(id));
  const loaded = await Promise.allSettled(entries.map((p) => presetText(index.base, p.id)));
  return entries
    .map((p, i) => ({ name: p.name, text: loaded[i].status === 'fulfilled' ? withRipple(engine, loaded[i].value) : null }))
    .filter((p) => p.text);
}

export async function home({ engine, stage, library }) {
  const [board, list] = await Promise.all([stage, playlist(engine, library)]);
  const label = $('#hero-now');
  const scene = board.scene({
    slot: $('.hero__stage'), sway: 4,
    view: (narrow) => (narrow
      ? { yaw: -18, pitch: 46, fov: 28, fit: 0.96, anchor: [0, 0.02] }
      : { yaw: -22, pitch: 44, fov: 28, fit: 0.94, anchor: [0.01, -0.03] }),
  });
  let i = 0;
  let timer = 0;
  // the next preset comes by itself only while the board is in front of the visitor
  const arm = () => {
    clearTimeout(timer);
    if (list.length > 1 && scene.shown && !motion.paused && !document.hidden) timer = setTimeout(() => play(i + 1), EACH);
  };
  const play = (n) => {
    i = n % list.length;
    label.textContent = list[i].name;
    scene.set(list[i].text);
    arm();
  };
  if (list.length) play(0);
  else label.closest('.hero__play').hidden = true; // nothing to play: no invitation to press keys
  $('#hero-next').addEventListener('click', () => play(i + 1));
  motion.subscribe(arm);
  document.addEventListener('visibilitychange', arm);
  return {
    enter(how) {
      scene.show(how);
      arm();
    },
    leave: () => clearTimeout(timer),
  };
}
