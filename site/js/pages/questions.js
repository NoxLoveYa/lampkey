// Questions: the open answer is the headline and the keyboard under it answers too. Every question has a picture on the board:
// the keys the answer is about are lit, all others stay white, and the camera turns to them. The board types the word once
// when its question is chosen.
// The questions are plain <details>, so they work without this file; on a wide window one of them is always open.

import { loadBrands } from '../data.js';
import { motion } from '../motion.js';

const $ = (s) => document.querySelector(s);
/** Where the answer stands over the board and the questions are a strip (pages.css). */
const WIDE = matchMedia('(min-width: 1000px)');
const TURN = 240; // ms: the board's way from one answer to the next
const TYPE_EVERY = 95; // ms from key to key of the word it types
const TYPE_HOLD = 80;

const keysOf = (word) => [...word.toUpperCase()].filter((c) => c >= 'A' && c <= 'Z').map((c) => `Key${c}`);

// The board as seen from the front, from the left with the Windows key close by, and from the right.
const FRONT = { yaw: -9, pitch: 44, fov: 28 };
const LEFT = { yaw: 16, pitch: 40, fov: 36 };
const RIGHT = { yaw: -13, pitch: 46, fov: 28 };
// By `data-board` of the question. `types`: the keys it presses, which are the lit ones; without them all keys are lit.
// `ghost`: a reactive answer has nothing lit until a key is pressed, so the board presses keys by itself.
const BOARDS = {
  vendors: { view: FRONT, colors: ['#ff8a1f', '#ff2f5e', '#ff8a1f'] }, // the name comes from the list of brands
  free: { view: { ...FRONT, yaw: 12 }, colors: ['#1fe08a', '#0aa3c2', '#1fe08a'], types: keysOf('free') },
  warning: { view: LEFT, colors: ['#ffb300', '#ff4a1f', '#ffb300'], types: ['MetaLeft'] },
  windows: { view: { ...LEFT, yaw: 11, pitch: 44 }, colors: ['#2f7bff', '#20c8ff', '#2f7bff'], types: ['MetaLeft'] },
  keys: { view: RIGHT, colors: ['#ffd23f', '#ff7a1f', '#ff2f5e'], ghost: true },
  share: { view: { ...FRONT, yaw: 0, pitch: 50 }, colors: ['#0f9d8f', '#3f7bff', '#a04dff', '#ff5fa2'], types: [] },
};

const presetOf = ({ colors, types, ghost }) => JSON.stringify({
  schema: 2, kind: 'profile', name: 'Questions', brightness: 1,
  layers: [
    { name: 'Your keys', effect: { type: 'ripple', speed: 1.4, colors: ghost ? colors : ['#ffffff', ...colors.slice(0, 2)] } },
    ...(ghost ? [] : [{ name: 'Answer', effect: { type: 'wave', speed: 0.45, direction: 'right', colors }, ...(types?.length ? { mask: [...new Set(types)] } : {}) }]),
  ],
});

const vendors = loadBrands().then((brands) => brands.map((b) => b.name));
const list = $('.faq__list');
const opened = () => list.querySelector('details[open]');

/** Tells the page how high the open answer is: the board's place starts under it. */
function measure() {
  const height = WIDE.matches && opened()?.querySelector('.answer').offsetHeight;
  if (height) list.parentElement.style.setProperty('--answer', `${height}px`);
}

/** The parts that need no keyboard. */
export function answers() {
  const questions = [...list.querySelectorAll('summary')];
  list.addEventListener('click', (e) => {
    // closing the open one would leave the place of the answer empty
    if (WIDE.matches && e.target.closest('summary')?.parentElement.open) e.preventDefault();
  });
  list.addEventListener('keydown', (e) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    const at = questions.indexOf(e.target);
    if (!step || at < 0 || !WIDE.matches || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    const next = questions[(at + step + questions.length) % questions.length];
    next.focus();
    next.parentElement.open = true;
  });
  WIDE.addEventListener('change', () => {
    if (WIDE.matches && !opened()) list.querySelector('details').open = true;
  });
  list.addEventListener('toggle', measure, true);
  addEventListener('resize', measure);
  document.fonts.ready.then(measure);
  // the answer about hardware lists the brands the app has
  vendors.then((names) => {
    if (names.length) $('#vendors').textContent = `Supported now: ${names.join(', ')}.`;
    measure();
  });
}

export async function questions({ stage, ground }) {
  const board = await stage;
  const ids = board.own.layout.keys.map((k) => k.id);
  let timers = [];

  const scenes = Object.fromEntries(Object.entries(BOARDS).map(([id, { view, ghost = false, ...o }]) => {
    const scene = board.scene({
      slot: $('.faq__stage'), sway: 3, ghost,
      view: (narrow) => ({ ...view, fit: narrow ? 0.98 : 0.94, maxH: 1, anchor: [0, 0] }),
    });
    scene.set(presetOf({ ghost, ...o }));
    scene.study(); // or its first picture would come late
    return [id, scene];
  }));
  vendors.then((names) => {
    if (!names.length) return; // all keys stay lit
    BOARDS.vendors.types = keysOf(names[0]); // shortcut: one name on the board, take turns when there are several brands
    scenes.vendors.set(presetOf(BOARDS.vendors));
  });

  const stop = () => {
    timers.forEach(clearTimeout);
    timers = [];
    board.player.letGo();
  };
  function type(keys) {
    if (motion.paused) return;
    keys.forEach((id, i) => {
      const key = ids.indexOf(id);
      const at = TURN / 2 + i * TYPE_EVERY;
      timers.push(setTimeout(() => board.player.press(key, true), at), setTimeout(() => board.player.press(key, false), at + TYPE_HOLD));
    });
  }

  let current = 'vendors'; // stays when a phone's visitor closes the open answer
  const read = () => (current = opened()?.dataset.board ?? current);
  list.addEventListener('toggle', (e) => {
    ground?.remeasure();
    if (!e.target.open || !scenes[current].shown || read() !== e.target.dataset.board) return;
    stop();
    scenes[current].show({ takes: TURN });
    type(BOARDS[current].types ?? []);
  }, true);
  return {
    enter: (how) => {
      measure();
      scenes[read()].show(how);
    },
    leave: stop,
  };
}
