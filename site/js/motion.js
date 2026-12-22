// One switch for everything that moves by itself on a page: the ground, the boards and the page's own transitions.
// It starts off when the visitor asks for reduced motion. `motion.bind(button)` makes a button the switch.

import { reducedMotion } from './player.js';

const listeners = new Set();
let paused = reducedMotion();

export const motion = {
  get paused() { return paused; },
  set(value) {
    if (paused === value) return;
    paused = value;
    document.documentElement.toggleAttribute('data-paused', paused);
    for (const l of listeners) l(paused);
  },
  /** Runs `fn(paused)` after every change. */
  subscribe(fn) {
    listeners.add(fn);
  },
  bind(button) {
    const show = () => {
      button.setAttribute('aria-pressed', String(paused));
      button.dataset.state = paused ? 'paused' : 'playing';
    };
    button.addEventListener('click', () => motion.set(!paused));
    motion.subscribe(show);
    show();
  },
};

// the system setting may change while the page is open
matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change', (e) => motion.set(e.matches));
