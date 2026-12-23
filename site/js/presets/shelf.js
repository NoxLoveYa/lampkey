// The opening of the presets page: a line of keyboards that glides through the first screen, each playing a preset of the
// library. The one under the pointer rises, answers the visitor's keys and opens on a click. One WebGL context draws them
// all (board-gl.js `drawBoards`). Every preset shown here is a card of the grid too, so the canvas itself is decoration.
// A board has an engine preview only while it is in the picture, and the line stands still while it is off screen, while
// motion is paused and while the detail is open. Without WebGL the opening is the title alone (`data-flat` on the host).

import { ambient } from '../ambient.js';
import { createGLBoard } from '../board-gl.js';
import { findPreset, loadLayout, presetText } from '../data.js';
import { createLive, keyIndex } from '../live.js';
import { motion } from '../motion.js';
import { operates, typing } from '../player.js';
import { studyPreset } from '../showcase.js';

// The app strip first (crates/gui/src/preset_list.rs), then fill for an index that lacks some of it.
const FEATURED = [
  'profile/lava-lamp-retro', 'profile/aurora', 'profile/water-drop-ink', 'profile/candles-vigil', 'effect/ice-ripple', 'profile/galaxy-tide',
  'profile/typing-heat-thermal', 'effect/sunset', 'profile/plankton-bay', 'profile/festival-night', 'profile/wasd-focus', 'effect/warm-white',
  'effect/candy', 'effect/pastel-cycle', 'effect/wildfire', 'effect/lagoon', 'effect/dusk',
];
const BOARDS = 10;
const FPS = 30;
const SPEED = 0.55; // key units per second
const GAP = 1.5; // key units between two boards
const RISE = 0.9;
const LOST_GIVE_UP = 3000; // ms
const NARROW = 760;
/** The camera of the line: the stage's board flies to the same place (pages/presets.js). */
export const shelfView = (narrow) => (narrow
  ? { yaw: 17, pitch: 44, fov: 24, fit: 0.72, anchor: [0.1, -0.1] }
  : { yaw: 20, pitch: 42, fov: 24, fit: 0.47, anchor: [0.3, -0.1] });

const idle = (work) => new Promise((done) => (window.requestIdleCallback ?? setTimeout)(() => done(work())));

/** host: holds the canvas and the label. open(id, from): shows a preset; `from`: where its board stands now (scene/stage.js restAt). */
export async function createShelf({ engine, index, host, label, open }) {
  const flat = () => { host.dataset.flat = ''; };
  const canvas = host.querySelector('canvas');
  const { layout, text: layoutText } = await loadLayout(innerWidth < NARROW ? 'generic/ansi-60' : 'generic/ansi-75');
  const wanted = FEATURED.map((id) => findPreset(index.presets, id)).filter(Boolean).slice(0, BOARDS);
  const chosen = wanted.length ? wanted : index.presets.slice(0, BOARDS);
  const files = await Promise.allSettled(chosen.map((p) => presetText(index.base, p.id)));
  const list = chosen.flatMap((p, i) => (files[i].status === 'fulfilled' && engine.validate(files[i].value) === null ? [{ id: p.id, name: p.name, text: files[i].value }] : []));

  let lostTimer = 0;
  const board = list.length ? createGLBoard(canvas, layout, {
    view: shelfView(innerWidth < NARROW),
    onLost: () => {
      lostTimer = setTimeout(() => {
        flat();
        clear(); // no line to play them on
      }, LOST_GIVE_UP);
    },
    onRestored: () => {
      clearTimeout(lostTimer);
      delete host.dataset.flat;
      frame(0);
    },
  }) : null;
  if (!board) {
    flat();
    return null;
  }

  const [W, D] = layout.size;
  const step = W + GAP;
  const keys = keyIndex(layout);
  const slots = new Map(); // place in the line -> { live, entry, rise }
  const lean = { x: 0, y: 0, tx: 0, ty: 0 };
  let travel = 0;
  let speed = 0; // eased, 0..1
  let over = null; // the place under the pointer
  let pointer = null; // [clientX, clientY]
  let shown = true; // on screen
  let suspended = true; // until the page is shown
  let items = []; // the boards of the last frame
  let raf = 0;
  let last = 0;

  const at = (place) => place * step - travel;
  const middle = () => Math.round(travel / step);

  // The places in the picture: from the middle out to both sides, as long as a board touches the canvas.
  function inView() {
    const r = canvas.getBoundingClientRect();
    const seen = (place) => {
      const xs = [-W / 2 - 1, W / 2 + 1].flatMap((dx) => [-D / 2, D / 2].map((z) => board.pointOf(at(place) + dx, 0, z)[0]));
      return Math.max(...xs) > r.left && Math.min(...xs) < r.right;
    };
    const mid = middle();
    const places = [mid];
    for (const dir of [-1, 1]) for (let p = mid + dir; Math.abs(p - mid) < 6 && seen(p); p += dir) places.push(p);
    return places;
  }

  function clear() {
    for (const s of slots.values()) s.live.free();
    slots.clear();
    host.dataset.previews = '0';
  }

  function keep(places) {
    for (const [place, s] of slots) {
      if (places.includes(place)) continue;
      s.live.free();
      slots.delete(place);
    }
    for (const place of places) {
      if (slots.has(place)) continue;
      const entry = list[((place % list.length) + list.length) % list.length];
      slots.set(place, { entry, rise: 0, live: createLive({ engine, text: entry.text, layout, layoutText }) });
    }
    host.dataset.previews = String(slots.size);
  }

  function placeUnder() {
    if (!pointer) return null;
    const p = board.floorAt(...pointer);
    if (!p || Math.abs(p[1]) > D / 2 + 0.5) return null;
    const place = Math.round((p[0] + travel) / step);
    return slots.has(place) && Math.abs(p[0] - at(place)) < W / 2 + 0.5 ? place : null;
  }

  function point(place) {
    if (place === over) return;
    if (slots.has(over)) slots.get(over).live.release();
    over = place;
    host.style.cursor = over === null ? '' : 'pointer';
    label.hidden = over === null;
    if (over !== null) label.firstElementChild.textContent = slots.get(over).entry.name;
  }

  function frame(dt) {
    if (board.lost || suspended || !shown) return;
    const k = dt ? 1 - Math.exp(-dt / 220) : 1;
    speed += ((over === null ? 1 : 0) - speed) * k;
    if (dt) travel += (speed * SPEED * dt) / 1000;
    lean.x += ((dt ? lean.tx : 0) - lean.x) * k;
    lean.y += ((dt ? lean.ty : 0) - lean.y) * k;
    board.mouse[0] = lean.x;
    board.mouse[1] = -lean.y;
    const v = shelfView(innerWidth < NARROW);
    board.setView({ ...v, yaw: v.yaw + lean.x * 1.6, pitch: v.pitch - lean.y * 1.6 });
    keep(inView());
    point(placeUnder());
    items = [...slots].map(([place, s]) => {
      s.rise += ((place === over ? RISE : 0) - s.rise) * k;
      const rgb = s.live.frame(dt).slice();
      return { place, rgb, pressed: s.live.pressed, at: [at(place), 0], lift: s.rise };
    }).sort((a, b) => b.place - a.place); // the line comes toward the viewer to the left
    board.drawBoards(items);
    if (over !== null) {
      const [x, y] = board.pointOf(at(over), 1.6, -D / 2);
      const r = host.getBoundingClientRect();
      label.style.translate = `${Math.round(x - r.left)}px ${Math.round(y - r.top)}px`;
    }
    if (!ambient.state.focusEl) ambient.focus(host);
    if (ambient.state.focusEl === host) ambient.push((items.find((i) => i.place === over) ?? items.reduce((a, b) => (Math.abs(b.at[0]) < Math.abs(a.at[0]) ? b : a))).rgb, dt || 400);
  }

  const active = () => shown && !suspended && !motion.paused && !document.hidden && !board.lost;
  function tick(ts) {
    raf = 0;
    if (!active()) return;
    raf = requestAnimationFrame(tick);
    const gap = ts - last;
    if (gap < 1000 / FPS - 2) return;
    last = ts;
    frame(Math.min(gap, 80));
  }
  // Goes on, or draws the still picture; a line that is not to be seen gives its previews back.
  function follow() {
    if (!shown || suspended) {
      point(null);
      clear();
      if (ambient.state.focusEl === host) ambient.focus(null);
      return;
    }
    if (motion.paused) {
      for (const s of slots.values()) s.live.rest();
      frame(0);
      return;
    }
    for (const s of slots.values()) s.live.resume();
    if (!raf && active()) {
      last = performance.now();
      raf = requestAnimationFrame(tick);
    }
  }

  // ---- the visitor ---------------------------------------------------------------------------------------------------
  host.addEventListener('pointermove', (e) => {
    pointer = e.pointerType === 'touch' ? null : [e.clientX, e.clientY];
    lean.tx = (e.clientX / innerWidth) * 2 - 1;
    lean.ty = (e.clientY / innerHeight) * 2 - 1;
    if (motion.paused) frame(0);
  });
  host.addEventListener('pointerleave', () => {
    pointer = null;
    if (motion.paused) frame(0);
  });
  host.addEventListener('click', (e) => {
    pointer = [e.clientX, e.clientY];
    const place = placeUnder();
    pointer = null;
    if (place !== null) open(slots.get(place).entry.id, { slot: canvas, view: shelfView, offset: () => at(place) });
  });
  const keyed = new Map(); // event.code -> [the board's preview, key]: its keyup goes where the press went
  const send = (live, key, down) => {
    live.press(key, down, motion.paused);
    if (motion.paused) frame(0);
  };
  addEventListener('keydown', (e) => {
    if (e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || typing(e.target) || operates(e) || !slots.has(over)) return;
    const key = keys.get(e.code);
    if (key === undefined) return;
    const { live } = slots.get(over);
    keyed.set(e.code, [live, key]);
    send(live, key, true);
  });
  addEventListener('keyup', (e) => {
    const was = keyed.get(e.code);
    if (keyed.delete(e.code)) send(...was, false);
  });
  addEventListener('blur', () => slots.forEach((s) => s.live.release()));

  new IntersectionObserver((es) => {
    shown = es[es.length - 1].isIntersecting;
    follow();
  }).observe(host);
  new ResizeObserver(() => {
    if (suspended) return; // a page that leaves keeps its picture
    board.resize();
    if (!raf) frame(0);
  }).observe(canvas);
  document.addEventListener('visibilitychange', follow);
  motion.subscribe(follow);
  board.resize();
  for (const { text } of list) await idle(() => studyPreset(() => engine.preview(text, layoutText, null), layout, text)); // so that the line shows at once
  return {
    /** The page is covered or left: no preview is held. */
    suspend(v) {
      if (suspended === v) return;
      suspended = v;
      if (v) board.drawBoards(items.filter((i) => i.place !== middle())); // the middle one goes on as the stage's board
      else {
        shown = true; // the observer says otherwise when it is not
        board.resize();
      }
      follow();
      if (!v && !motion.paused) frame(0); // no wait for the loop
    },
    /** The key colours of the board in the middle, or null, and where it stands, in key units from the middle. */
    lead: () => items.find((i) => i.place === middle())?.rgb ?? null,
    offset: () => at(middle()),
  };
}
