// The home page's live parts: the hero keyboard, the Lighting window and the small boards in the feature cards.

import { engineReady, loadPresetIndex, presetText, loadLayout, loadVendors } from './data.js';
import { createPlayer, reducedMotion } from './player.js';
import { ambient } from './ambient.js';
import { startFluid } from './fluid.js';

const $ = (s, r = document) => r.querySelector(s);
const STILL_AT = 1100;
const FEATURED = 8;
// True when the engine takes the preset file.
const accepts = (engine, text) => {
  try {
    return engine.validate(text) === null;
  } catch {
    return false;
  }
};

// A loop that is not the page's subject plays for a few seconds on screen, rests on its picture and wakes on hover or focus.
const CALM_AFTER = 4000;
function calm(player, el) {
  let timer = 0;
  const wake = () => {
    clearTimeout(timer);
    player.play();
    timer = setTimeout(() => player.pause(), CALM_AFTER);
  };
  const rest = () => {
    clearTimeout(timer);
    player.pause();
  };
  new IntersectionObserver((es) => (es[es.length - 1].isIntersecting ? wake() : rest()), { threshold: 0.3 }).observe(el);
  el.addEventListener('pointerenter', wake);
  el.addEventListener('focusin', wake);
}

// ---- hero: a lit keyboard that plays the library's presets one after another --------------------------------
async function hero(engine, index) {
  const canvas = $('#hero-board');
  if (!canvas) return;
  // A generic board: the full-size one on a wide screen, a tenkeyless below it, a 60 % on a phone.
  const { layout, text } = await loadLayout(innerWidth < 640 ? 'generic/ansi-60' : innerWidth < 1100 ? 'generic/ansi-tkl' : 'generic/ansi-full');
  // The playing keyboard lights the page: its colours go to the ground (ambient.js).
  const player = createPlayer({
    engine, canvas, layout, layoutText: text, ghost: true, margin: 44, pad: 0.55,
    onFrame: (rgb, dt) => ambient.push(rgb, player.playing ? dt : 400),
  });
  ambient.focus(canvas);
  const label = $('#hero-now');
  const toggle = $('#hero-pause');
  // A short featured list: the first presets of the index that load and that the engine accepts.
  const featured = index.presets.slice(0, FEATURED);
  const loaded = await Promise.allSettled(featured.map((p) => presetText(index.base, p.id)));
  const list = [];
  const texts = [];
  loaded.forEach((r, k) => {
    if (r.status !== 'fulfilled' || !accepts(engine, r.value)) return;
    list.push(featured[k]);
    texts.push(r.value);
  });
  if (!list.length) {
    toggle.hidden = true;
    return;
  }
  let i = 0;
  let timer = 0;
  let paused = reducedMotion() || player.board.kind !== 'gl';

  // Shows preset `n`, or the next one that builds (each listed preset once at most).
  const show = (n) => {
    for (let tries = 0; tries < list.length; tries++) {
      i = (n + tries) % list.length;
      try {
        player.setPreset(texts[i], paused ? STILL_AT : 0);
      } catch {
        continue;
      }
      const p = list[i];
      label.textContent = player.reactive ? `${p.name}: press any key` : p.name;
      return;
    }
  };
  const next = () => {
    show(i + 1);
    timer = setTimeout(next, player.reactive ? 10000 : 7000);
  };
  const setPaused = (v) => {
    paused = v;
    clearTimeout(timer);
    toggle.setAttribute('aria-pressed', String(v));
    toggle.setAttribute('aria-label', v ? 'Play the keyboard animation' : 'Pause the keyboard animation');
    toggle.dataset.state = v ? 'paused' : 'playing';
    if (v) {
      player.pause();
      player.showAt(STILL_AT);
    } else {
      player.setPreset(texts[i], 0);
      player.play();
      timer = setTimeout(next, player.reactive ? 10000 : 7000);
    }
  };
  toggle.addEventListener('click', () => setPaused(!paused));
  if (player.board.kind !== 'gl') toggle.hidden = true;
  show(0);
  if (paused) {
    toggle.setAttribute('aria-pressed', 'true');
    toggle.setAttribute('aria-label', 'Play the keyboard animation');
    toggle.dataset.state = 'paused';
  } else {
    player.play();
    timer = setTimeout(next, 7000);
  }
}

// ---- the Lighting window: three real layers, each one can be switched off -----------------------------------
const WINDOW_LAYERS = [
  { id: 'keys', name: 'WASD and Esc', type: 'Paint', layer: { name: 'Keys', effect: { type: 'paint', keys: { Escape: '#ff3b3b', KeyW: '#ffffff', KeyA: '#ffffff', KeyS: '#ffffff', KeyD: '#ffffff' } } } },
  { id: 'wave', name: 'Wave', type: 'Wave', layer: { name: 'Wave', effect: { type: 'wave', speed: 0.9, direction: 'right', colors: ['#1de9b6', '#2f6bff', '#9b5cff'] } } },
  { id: 'base', name: 'Base colour', type: 'Static', layer: { name: 'Base colour', effect: { type: 'static', colors: ['#0b1a3a'] } } },
];

async function lightingWindow(engine) {
  const canvas = $('#win-board');
  if (!canvas) return;
  const { layout, text } = await loadLayout('generic/ansi-75');
  const player = createPlayer({ engine, canvas, layout, layoutText: text, gl: false, fps: 30, margin: 4, pad: 0.4 });
  const on = new Set(WINDOW_LAYERS.map((l) => l.id));
  const build = () => JSON.stringify({ schema: 2, kind: 'profile', name: 'Gaming', brightness: 1, layers: WINDOW_LAYERS.filter((l) => on.has(l.id)).map((l) => l.layer) });
  const apply = () => player.setPreset(build(), player.playing ? undefined : STILL_AT);
  apply();
  for (const btn of document.querySelectorAll('[data-layer]')) {
    btn.addEventListener('click', () => {
      const id = btn.dataset.layer;
      const now = !on.has(id);
      if (now) on.add(id);
      else on.delete(id);
      btn.setAttribute('aria-pressed', String(now));
      btn.closest('.lw-row').classList.toggle('is-off', !now);
      apply();
    });
  }
  if (reducedMotion()) player.showAt(STILL_AT);
  else calm(player, canvas.closest('.lw'));
}

// ---- small boards in the feature cards ------------------------------------------------------------------------
async function minis(engine, index) {
  const listed = new Set(index.presets.map((p) => p.id));
  const { layout, text } = await loadLayout('generic/ansi-60');
  for (const canvas of document.querySelectorAll('canvas[data-preset]')) {
    const id = canvas.dataset.preset;
    try {
      const body = await presetText(listed.has(id) ? index.base : 'samples', id);
      const player = createPlayer({ engine, canvas, layout, layoutText: text, gl: false, fps: 24, legends: false, ghost: true, margin: 10, pad: 0.35, look: 'lit' });
      player.setPreset(body, STILL_AT);
      if (reducedMotion() || canvas.hasAttribute('data-still')) player.showAt(STILL_AT);
      else calm(player, canvas.closest('.panel'));
    } catch (e) {
      console.warn(e); // one card without its board; the others still play
    }
  }
}

// The FAQ answer about hardware lists the vendors of the signed provider catalog.
async function vendors() {
  const out = $('#vendors');
  const list = await loadVendors();
  if (out && list.length) out.textContent = `Supported now: ${list.join(', ')}.`;
}

async function main() {
  startFluid($('#ground-canvas'));
  const [engine, index] = await Promise.all([engineReady(), loadPresetIndex()]);
  await Promise.allSettled([hero(engine, index), lightingWindow(engine), minis(engine, index), vendors()]).then((rs) => {
    for (const r of rs) if (r.status === 'rejected') console.warn(r.reason);
  });
}

main().catch((e) => console.warn(e));
