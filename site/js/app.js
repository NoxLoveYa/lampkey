// Starts the site. One document holds every page (site/template.html): the ground, the engine, the large keyboard and the
// preset library are made once and stay; the page shown is entered, the one before it is left, and nothing is loaded again.
// The page the visitor came for is made first. The others follow when it is on the screen and nothing else is to do, so
// that they stand ready before the first click.
//
// A page module (js/pages/) gives a function that makes the page from what all of them share, and returns
//   enter({ moving, dir, moved })   the page is shown: play. moving: it comes with a change of page (transition.js)
//   leave()                         it is not any more: no preview, no timer
//   prepare()                       work that makes the first `enter` quick, done ahead of time
// A page that fails leaves the others alone: its text and links are plain HTML.

import { engineReady, loadPresetIndex } from './data.js';
import { startFluid } from './fluid.js';
import { motion } from './motion.js';
import { createMark, menu } from './nav.js';
import { effects } from './pages/effects.js';
import { home } from './pages/home.js';
import { install } from './pages/install.js';
import { layers } from './pages/layers.js';
import { answers, questions } from './pages/questions.js';
import { share } from './pages/share.js';
import { tray, trayWindow } from './pages/tray.js';
import { createRouter } from './router.js';
import { createStage } from './scene/stage.js';
import { changePage } from './transition.js';

const $ = (s) => document.querySelector(s);
const MAKE = {
  home, layers, effects, share, tray, install, questions,
  presets: async (site) => (await import('./pages/presets.js')).presets(site),
};

// A slider paints its track up to the thumb from `--v`.
function sliders() {
  for (const input of document.querySelectorAll('.slider')) {
    const show = () => {
      const part = (input.value - input.min) / (input.max - input.min);
      input.style.setProperty('--v', `${part * 100}%`);
      const out = input.closest('label')?.querySelector('output');
      if (out) out.textContent = `${input.value}%`;
    };
    input.addEventListener('input', show);
    show();
  }
}

/** Resolves when the browser has nothing better to do. */
const idle = () => new Promise((done) => {
  if (window.requestIdleCallback) requestIdleCallback(done, { timeout: 1200 });
  else setTimeout(done, 60);
});

const once = (make) => {
  let made = null;
  return () => (made ??= make());
};

async function main() {
  const ground = startFluid($('#ground-canvas'));
  motion.bind($('#motion-toggle'));
  menu();
  const mark = createMark();
  sliders();
  trayWindow();
  answers();

  const engine = engineReady();
  const stage = once(async () => createStage({ engine: await engine, host: $('#board') }));
  const library = once(loadPresetIndex);
  const making = new Map(); // page id -> its module on the way
  const ready = new Map(); // page id -> the module
  let shown = null; // the module that was entered

  const make = (id) => {
    if (!making.has(id)) {
      making.set(id, engine.then((e) => MAKE[id]({
        engine: e, ground, idle, library, get stage() { return stage(); },
      })).then((page) => ready.set(id, page)).catch((e) => console.warn(e)));
    }
    return making.get(id);
  };

  const enter = (id, how) => {
    shown = ready.get(id) ?? null;
    if (shown) shown.enter(how);
  };

  const router = createRouter(({ id, from, to, dir, scroll }) => {
    if (shown) shown.leave?.();
    shown = null;
    const moved = changePage({ from, to, dir, scroll });
    mark.move();
    if (ground) ground.sweep(dir, moved);
    if (ready.has(id)) enter(id, { moving: true, dir, moved });
    else make(id).then(() => { if (router.current === id && !shown) enter(id, { moving: false, dir: 0, moved: 0 }); });
  });

  const first = router.current;
  await make(first);
  if (router.current === first && !shown) {
    enter(first, { moving: false, dir: 0, moved: 0 });
    if (!scrollY && router.scroll) scrollTo({ top: router.scroll, behavior: 'instant' });
  }
  await new Promise((done) => { document.readyState === 'complete' ? done() : addEventListener('load', done, { once: true }); });
  for (const id of Object.keys(MAKE)) {
    await idle();
    await make(id);
    await idle();
    await ready.get(id)?.prepare?.();
  }
  document.documentElement.dataset.ready = ''; // every page stands ready (a check waits for it)
}

main().catch((e) => console.warn(e));
