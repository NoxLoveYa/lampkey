// A 3D keyboard as part of the page: player.js drives it with the real effects engine, and the stage adds what makes it
// belong to the scene. The camera sways with the pointer and with the scroll, a click or tap presses the key under it,
// a press sends a ring over the ground, and the board's colours light the ground while it is the board in view.
//
//   const stage = await createStage({ engine, canvas, layoutId, view, ... });
//   stage.player.setPreset(text)
//
// view(narrow): the resting camera (camera.js) for a wide or a narrow screen.
// lamps: the light of the room (board-gl.js).
// release: false keeps the board's context while it is off screen (a dialog).
// sway: degrees the camera leans at most. ghost: a reactive preset presses keys by itself while nobody types.
// onKey(id, down): a key the visitor pressed (pointer or keyboard); return true to keep the press from the engine (painting a key).
// onPress(key, down): every press the engine got, the board's own ones too.
// before(board, rgb, dt, t): runs ahead of every draw. drawWith(board): the draw function to use instead of its own.

import { ambient } from '../ambient.js';
import { createGLBoard } from '../board-gl.js';
import { loadLayout } from '../data.js';
import { motion } from '../motion.js';
import { createPlayer } from '../player.js';

export const NARROW = 760; // CSS pixels
export const STILL_AT = 1100; // ms: the engine time of a still board
const ENTER = 1; // s: the camera settles this long after a board first shows
const RING = 0.9;

const lean = { x: 0, y: 0 };
addEventListener('pointermove', (e) => {
  if (e.pointerType === 'touch') return;
  lean.x = (e.clientX / innerWidth) * 2 - 1;
  lean.y = (e.clientY / innerHeight) * 2 - 1;
}, { passive: true });

const mix = (a, b, k) => a + (b - a) * k;

export async function createStage({ engine, canvas, layoutId, view, sway = 3, travel = 9, ghost = false, release = true, lamps = 1, onKey = null, onPress = null, before = null, drawWith = null }) {
  const host = canvas.parentElement;
  const { layout, text } = await loadLayout(layoutId);
  const ids = layout.keys.map((k) => k.id);
  const eased = { x: 0, y: 0 };
  const byPointer = new Map(); // pointer id: key index
  let board = null;
  let since = 0;
  let last = null; // the colours of the last frame, for the ring of a press

  function aim(dt) {
    const k = motion.paused ? 1 : 1 - Math.exp(-dt / 260);
    eased.x = mix(eased.x, motion.paused ? 0 : lean.x, k);
    eased.y = mix(eased.y, motion.paused ? 0 : lean.y, k);
    const v = view(innerWidth < NARROW);
    const r = host.getBoundingClientRect();
    // how far the board is from the middle of the screen: -1 above it, 1 below it
    const off = motion.paused ? 0 : Math.max(-1, Math.min(1, (r.top + r.height / 2 - innerHeight / 2) / innerHeight));
    since += dt / 1000;
    const enter = motion.paused ? 0 : (1 - Math.min(1, since / ENTER)) ** 3;
    board.mouse[0] = eased.x;
    board.mouse[1] = -eased.y;
    board.setView({ ...v, yaw: v.yaw + eased.x * sway + off * travel * 0.5 + enter * 9, pitch: v.pitch - eased.y * sway * 0.7 - off * travel + enter * 12, fit: v.fit * (1 - enter * 0.08) });
  }

  // the GL board while it is the one that draws: a context lost for good leaves a flat board in its place
  const solid = () => (player.board?.kind === 'gl' ? board : null);

  // true when `onKey` took the key that goes down or up
  function taken(key, down) {
    if (!onKey || !onKey(ids[key], down)) return false;
    if (down && solid()) {
      const [x, y] = board.screenOf(key);
      ambient.ring(x, y, ringColor(key));
    }
    return true;
  }

  const player = createPlayer({
    engine, canvas, layout, layoutText: text, ghost, release,
    intercept: (key) => ids[key] !== 'Tab' && taken(key, true), // Tab moves the focus: it paints nothing
    makeGL: (el, l, opts) => {
      const b = createGLBoard(el, l, { ...opts, lamps, view: view(innerWidth < NARROW) });
      board = b;
      since = 0;
      return b && drawWith ? { ...b, draw: drawWith(b) } : b;
    },
    onFrame: (rgb, dt, t) => {
      last = rgb ? rgb.slice() : null;
      if (ambient.state.focusEl === host) ambient.push(rgb, player.playing ? dt : 400);
      if (solid()) aim(dt);
      if (before) before(solid(), rgb, dt, t);
    },
    onPress: (key, down, byVisitor) => {
      if (onPress) onPress(key, down);
      if (!down || !solid() || !byVisitor) return;
      const [x, y] = board.screenOf(key);
      ambient.ring(x, y, ringColor(key));
    },
  });

  // The colour the key shows, or ice for an unlit key.
  function ringColor(key) {
    const c = last ? [0, 1, 2].map((i) => (last[key * 3 + i] / 255) ** 2.2) : [0, 0, 0];
    const top = Math.max(...c);
    return top < 0.05 ? [0.3 * RING, 0.7 * RING, RING] : c.map((v) => (v / top) * RING);
  }

  const keyUnder = (e) => solid()?.keyAt(e.clientX, e.clientY) ?? -1;
  const press = (key, down) => {
    if (key >= 0 && !taken(key, down)) player.press(key, down);
  };
  host.addEventListener('pointerdown', (e) => {
    if (e.button || e.target.closest('button, a, input, label')) return;
    const key = keyUnder(e);
    if (key < 0) return;
    byPointer.set(e.pointerId, key);
    press(key, true);
  });
  // A mouse held down plays the keys it runs over; a finger that moves is scrolling the page.
  host.addEventListener('pointermove', (e) => {
    if (e.pointerType === 'touch') return;
    const key = keyUnder(e);
    host.style.cursor = key < 0 ? '' : 'pointer';
    if (!byPointer.has(e.pointerId) || key === byPointer.get(e.pointerId)) return;
    press(byPointer.get(e.pointerId), false);
    byPointer.set(e.pointerId, key);
    press(key, true);
  });
  const letGo = (e) => {
    if (!byPointer.has(e.pointerId)) return;
    press(byPointer.get(e.pointerId), false);
    byPointer.delete(e.pointerId);
  };
  addEventListener('pointerup', letGo);
  addEventListener('pointercancel', letGo);

  new IntersectionObserver((es) => {
    const e = es[es.length - 1];
    if (e.isIntersecting) ambient.focus(host);
    else if (ambient.state.focusEl === host) ambient.focus(null);
  }, { threshold: 0.45 }).observe(host);

  const follow = () => {
    if (motion.paused) {
      player.pause();
      if (ghost) player.showStill();
      else player.showAt(STILL_AT);
    } else {
      player.play();
    }
  };
  motion.subscribe(follow);
  return {
    player,
    layout,
    layoutText: text,
    follow,
    get board() { return solid(); },
  };
}
