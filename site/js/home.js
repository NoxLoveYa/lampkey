// The home page: starts the ground and one module per section (js/home/). A section that fails leaves the others alone.

import { engineReady, loadPresetIndex, loadVendors } from './data.js';
import { startFluid } from './fluid.js';
import { motion } from './motion.js';
import { menu } from './nav.js';
import { hero } from './home/hero.js';
import { layers } from './home/layers.js';
import { effects } from './home/effects.js';
import { file } from './home/file.js';
import { tray, trayWindow, closing } from './home/tray.js';
import { install } from './home/install.js';

const $ = (s) => document.querySelector(s);

// The FAQ answer about hardware lists the vendors of the signed provider catalog.
async function vendors() {
  const list = await loadVendors();
  if (list.length) $('#vendors').textContent = `Supported now: ${list.join(', ')}.`;
}

// A slider paints its track up to the thumb from `--v`.
function sliders() {
  for (const input of document.querySelectorAll('.slider')) {
    const show = () => {
      const share = (input.value - input.min) / (input.max - input.min);
      input.style.setProperty('--v', `${share * 100}%`);
      const out = input.closest('label')?.querySelector('output');
      if (out) out.textContent = `${input.value}%`;
    };
    input.addEventListener('input', show);
    show();
  }
}

async function main() {
  startFluid($('#ground-canvas'));
  motion.bind($('#motion-toggle'));
  menu();
  sliders();
  trayWindow();
  const engine = engineReady();
  // only the hero reads the preset library: without it the other sections still play
  const index = loadPresetIndex().catch((e) => {
    console.warn(e);
    return null;
  });
  const parts = await Promise.allSettled([
    vendors(),
    engine.then(async (e) => hero(e, await index)),
    ...[layers, effects, file, tray, install, closing].map((part) => engine.then(part)),
  ]);
  for (const p of parts) if (p.status === 'rejected') console.warn(p.reason);
}

main().catch((e) => console.warn(e));
