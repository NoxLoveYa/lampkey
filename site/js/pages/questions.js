// Questions: the list of questions with the chosen answer beside it, and the keyboard under the answer.
// The list is plain <details>, so it works without this file; on a wide screen one of them is always open.

import { loadVendors } from '../data.js';

const $ = (s) => document.querySelector(s);
const PLAYS = JSON.stringify({
  schema: 2, kind: 'profile', name: 'Questions', brightness: 1,
  layers: [
    { name: 'Your keys', effect: { type: 'ripple', speed: 1.4, colors: ['#ffffff', '#ffd1a8', '#ff6f91'] } },
    { name: 'Slow wave', effect: { type: 'wave', speed: 0.35, direction: 'left', colors: ['#ff9a5c', '#c2407a', '#6a3fd0', '#ff9a5c'] } },
  ],
});
/** Where the answer stands beside the list (pages.css). */
const BESIDE = matchMedia('(min-width: 1000px)');

/** The parts that need no keyboard. */
export function answers() {
  $('.faq__list').addEventListener('click', (e) => {
    // closing the open one would leave the place of the answer empty
    if (BESIDE.matches && e.target.closest('summary')?.parentElement.open) e.preventDefault();
  });
  BESIDE.addEventListener('change', () => {
    if (BESIDE.matches && !$('.faq__list details[open]')) $('.faq__list details').open = true;
  });
  // the answer about hardware lists the vendors of the signed provider catalog
  loadVendors().then((list) => {
    if (list.length) $('#vendors').textContent = `Supported now: ${list.join(', ')}.`;
  });
}

export async function questions({ stage, ground }) {
  // another answer, another place where the ground is dim
  $('.faq__list').addEventListener('toggle', () => ground?.remeasure(), true);
  const scene = (await stage).scene({
    slot: $('.faq__stage'), sway: 4,
    view: (narrow) => ({ yaw: narrow ? -14 : -24, pitch: narrow ? 44 : 38, fov: 30, fit: 0.98, maxH: 1, anchor: [0, 0] }),
  });
  scene.set(PLAYS);
  return { enter: (how) => scene.show(how) };
}
