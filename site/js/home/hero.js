// The first screen: a compact keyboard lying on the ground, playing the library's presets one after another. A ripple layer
// runs on top of each of them (a real layer of the engine), so any key the visitor presses always answers.

import { presetText } from '../data.js';
import { motion } from '../motion.js';
import { createStage } from '../scene/stage.js';

const $ = (s) => document.querySelector(s);
const FEATURED = ['effect/synthwave', 'effect/aurora', 'effect/neon-cycle', 'effect/ocean-wave', 'effect/rainbow', 'effect/deep-sea'];
const EACH = 9000; // ms
const RIPPLE = { name: 'Your keys', effect: { type: 'ripple', speed: 1.6, colors: ['#ffffff', '#8fe4ff', '#2f6bff'] } };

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

export async function hero(engine, index) {
  const canvas = $('#hero-board');
  const label = $('#hero-now');
  const next = $('#hero-next');
  const byId = new Map((index?.presets ?? []).map((p) => [p.id, p]));
  const wanted = FEATURED.filter((id) => byId.has(id));
  const entries = (wanted.length ? wanted : [...byId.keys()].slice(0, 6)).map((id) => byId.get(id));
  const loaded = await Promise.allSettled(entries.map((p) => presetText(index.base, p.id)));
  const list = entries
    .map((p, i) => ({ name: p.name, text: loaded[i].status === 'fulfilled' ? withRipple(engine, loaded[i].value) : null }))
    .filter((p) => p.text);

  const stage = await createStage({
    engine, canvas, layoutId: innerWidth < 760 ? 'generic/ansi-60' : 'generic/ansi-75',
    view: (narrow) => (narrow
      ? { yaw: -18, pitch: 46, fov: 28, fit: 1.0, anchor: [0.02, 0.02] }
      : { yaw: -22, pitch: 44, fov: 28, fit: 0.94, anchor: [0.01, -0.03] }),
    sway: 4,
  });
  if (!list.length) {
    label.closest('.hero__play').hidden = true; // nothing to play: no invitation to press keys
    return;
  }
  let i = 0;
  let timer = 0;
  let seen = false;
  // the next preset comes by itself only while the board is in front of the visitor
  const arm = () => {
    clearTimeout(timer);
    if (seen && !motion.paused && !document.hidden) timer = setTimeout(() => show(i + 1), EACH);
  };
  const show = (n) => {
    i = n % list.length;
    label.textContent = list[i].name;
    stage.player.setPreset(list[i].text, motion.paused ? stage.player.time : 0);
    if (motion.paused) stage.follow();
    arm();
  };
  next.addEventListener('click', () => show(i + 1));
  motion.subscribe(arm);
  document.addEventListener('visibilitychange', arm);
  new IntersectionObserver((es) => {
    seen = es[es.length - 1].isIntersecting;
    arm();
  }).observe(canvas.parentElement);
  show(0);
  stage.follow();
}
