// The change of page, as one gesture: a crest of light runs over the ground against the way the pages move (fluid.js), what it
// reaches of the old page leaves with it, and the new page's parts come in right behind it. The keyboard travels at the same
// time (scene/stage.js). Transform and opacity only, on the elements marked `data-part`:
//   data-part          slides and fades
//   data-part="fade"   fades where it stands
//   data-part="board"  a board of the page's own: it comes in when the travelling one has arrived (scene/stage.js PASS)
// A change may start while the one before still runs: its parts leave from where they are.

import { motion } from './motion.js';

/** How long the crest takes from one side of the window to the other, ms (fluid.js draws it at the same pace). */
export const CROSS = 210;
const OUT = 85; // ms a part takes to leave
const IN = 185; // and to come in
const AHEAD = 0.45; // the parts go ahead of the crest: the share of its time after which they move
const BEHIND = 70; // ms the new part comes in after the old one at its place began to leave: the two are not read as one
const WAY = 72; // CSS pixels a part travels
const LAND = 'cubic-bezier(.16, .9, .3, 1)';

let running = null; // { from, animations, timer }

const partsOf = (section) => [...section.querySelectorAll('[data-part]')].filter((el) => {
  const r = el.getBoundingClientRect();
  return r.width && r.bottom > -80 && r.top < innerHeight + 80;
});

/** When the crest is over the middle of `el`. Going right it runs from the right side to the left one. */
function reached(el, dir) {
  const r = el.getBoundingClientRect();
  const x = Math.min(1, Math.max(0, (r.left + Math.min(r.width, innerWidth) / 2) / innerWidth));
  return CROSS * (dir > 0 ? 1 - x : x);
}

/** Ends the change that is under way: the page it came from is gone. */
function finish() {
  if (!running) return;
  const { from, animations, timer } = running;
  running = null;
  clearTimeout(timer);
  from.hidden = true;
  from.inert = false;
  delete from.dataset.leaving;
  from.style.top = '';
  for (const a of animations) a.cancel();
}

/**
 * Shows `to` instead of `from` and puts the window at `scroll`. Returns how far the window has scrolled back.
 */
export function changePage({ from, to, dir, scroll }) {
  const old = scrollY;
  // where the parts stand now, also in the middle of a change
  const now = motion.paused ? [] : partsOf(from).map((el) => {
    const s = getComputedStyle(el);
    return { el, opacity: Number(s.opacity), transform: s.transform, at: reached(el, dir) };
  });
  finish();
  delete document.documentElement.dataset.first; // the entrance of the first page is over
  to.hidden = false;
  if (motion.paused) {
    from.hidden = true;
    scrollTo({ top: scroll, behavior: 'instant' });
    return old - scrollY;
  }
  from.dataset.leaving = '';
  from.inert = true;
  scrollTo({ top: scroll, behavior: 'instant' });
  const moved = old - scrollY;
  from.style.top = `${-moved}px`;

  const animations = [];
  const play = (el, frames, options) => animations.push(el.animate(frames, { fill: 'both', ...options }));
  const gone = `translate3d(${-dir * WAY}px, 0, 0)`;
  for (const { el, opacity, transform, at } of now) {
    const still = el.dataset.part;
    play(el, [{ opacity, ...(still ? {} : { transform }) }, { opacity: 0, ...(still ? {} : { transform: gone }) }], { duration: OUT, delay: still ? 0 : at * AHEAD, easing: 'cubic-bezier(.5, 0, .9, .6)' });
  }
  let end = CROSS;
  for (const el of partsOf(to)) {
    const kind = el.dataset.part;
    const delay = kind === 'board' ? 215 : kind === 'fade' ? BEHIND : at(el);
    const frames = kind ? [{ opacity: 0, offset: 0 }] : [{ opacity: 0, transform: `translate3d(${dir * WAY}px, 0, 0)`, offset: 0 }];
    play(el, frames, { duration: kind === 'board' ? 130 : IN, delay, easing: kind === 'board' ? 'linear' : LAND, fill: 'backwards' });
    end = Math.max(end, delay + IN);
  }
  function at(el) {
    return BEHIND + reached(el, dir) * AHEAD;
  }
  running = { from, animations, timer: setTimeout(finish, end + 16) };
  return moved;
}

motion.subscribe((paused) => { if (paused) finish(); });
