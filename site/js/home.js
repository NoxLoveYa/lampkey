// The home page: starts the ground and one module per section (js/home/). A section that fails leaves the others alone.

import { engineReady, loadPresetIndex, loadVendors } from './data.js';
import { startFluid } from './fluid.js';
import { motion } from './motion.js';
import { hero } from './home/hero.js';
import { layers } from './home/layers.js';
import { effects } from './home/effects.js';
import { file } from './home/file.js';
import { tray, closing } from './home/tray.js';
import { install } from './home/install.js';

const $ = (s) => document.querySelector(s);

// The FAQ answer about hardware lists the vendors of the signed provider catalog.
async function vendors() {
  const list = await loadVendors();
  if (list.length) $('#vendors').textContent = `Supported now: ${list.join(', ')}.`;
}

function menu() {
  const button = $('#menu-toggle');
  const nav = $('.nav');
  const set = (open) => {
    nav.toggleAttribute('data-open', open);
    button.setAttribute('aria-expanded', String(open));
  };
  button.addEventListener('click', () => set(!nav.hasAttribute('data-open')));
  nav.addEventListener('click', (e) => { if (e.target.closest('a')) set(false); });
  addEventListener('pointerdown', (e) => { if (!nav.contains(e.target)) set(false); });
  addEventListener('keydown', (e) => {
    if (e.key !== 'Escape' || !nav.hasAttribute('data-open')) return;
    set(false);
    button.focus();
  });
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
  const [engine, index] = await Promise.all([engineReady(), loadPresetIndex()]);
  const parts = await Promise.allSettled([hero(engine, index), layers(engine), effects(engine), file(engine), tray(engine, index), install(engine), closing(engine), vendors()]);
  for (const p of parts) if (p.status === 'rejected') console.warn(p.reason);
}

main().catch((e) => console.warn(e));
