// The one large keyboard of the site. It lies on a canvas as large as the window, behind the text, and every page shows it
// as a scene of its own: a place (its `.slot`, set by CSS), a camera and a preset. Going from one scene to the next is one
// move of the camera, so the board glides to its new place while its colours turn into the new ones; nothing is made anew.
// player.js drives it with the real effects engine. The camera leans with the pointer, a click or tap presses the key under
// it, a press sends a ring over the ground, and the board's colours light the ground.
//
//   const stage = await createStage({ engine, host });
//   const scene = stage.scene({ slot, view, ... });
//   scene.set(text);       // the preset, now or for the next time the scene is shown
//   scene.show({ dir });   // the board goes there; the scene before it ends. `takes`: how long that is, ms
//   scene.useBoard({ layout, text }); // another keyboard than the pages' own
//   stage.rest();          // no board: nothing is drawn, no key is heard, no preview is held
//
// Of a scene:
// view(narrow): the resting camera (camera.js) for a wide or a narrow screen, as if the slot were the whole canvas.
// sway: degrees the camera leans at most. ghost: a reactive preset presses keys by itself while nobody types.
// types: with `ghost`, those are a few keys now and then, as somebody types; the first one as the board arrives.
// inside: the element the board is moved into (a dialog, which covers the rest of the page).
// passes: the board only goes there and hands over to a board of the page's own that stands at the same place; `lead()`: that
//   one's key colours now, or null, and `offset()`: how far it stands from the middle, in key units. The next scene starts there.
// onKey(id, down): a key the visitor pressed (pointer or keyboard); return true to keep the press from the engine (painting a key).
// onPress(key, down): every press the engine got, the board's own ones too.
// before(board, dt, t, share): runs ahead of every draw; board: null when it is flat; share: how much of the way there is done.
// sheets(shown): what floats over the board (board-gl.js drawStack). It is asked on after the scene has ended, until it gives none.
// drop(): the sheets are not drawn any more.

import { ambient } from '../ambient.js';
import { createGLBoard } from '../board-gl.js';
import { loadLayout } from '../data.js';
import { motion } from '../motion.js';
import { createPlayer } from '../player.js';
import { CAP_TOP } from './meshes.js';

export const NARROW = 760; // CSS pixels
/** How long a change of page takes, ms: the board, the ground and the text move together. */
export const CHANGE = 350;
const PASS = 240; // ms: the way to a place where it hands over, so that it stands there before the other one shows
const STILL_AT = 1100; // ms: the engine time of a still board
const ENTER = 1000; // ms: the camera settles this long after the board first shows
const RECOLOUR = 260; // ms
const RING = 0.9;
const BELOW = 60; // CSS pixels kept under a slot for the board's shadow
// a press on these is theirs, also where the board lies behind them
const COVERS = 'a, button, input, label, summary, pre, .sheet, .nav, .detail__bar';

const lean = { x: 0, y: 0 };
addEventListener('pointermove', (e) => {
  if (e.pointerType === 'touch') return;
  lean.x = (e.clientX / innerWidth) * 2 - 1;
  lean.y = (e.clientY / innerHeight) * 2 - 1;
}, { passive: true });

const mix = (a, b, k) => a + (b - a) * k;
const smooth = (k) => { const t = Math.max(0, Math.min(1, k)); return t * t * (3 - 2 * t); };
/** The way of the board: off at once, and a soft landing. */
const ease = (t) => mix(smooth(t), 1 - (1 - t) ** 4, 0.62);
const later = (fn) => (window.requestIdleCallback ? requestIdleCallback(fn, { timeout: 1500 }) : setTimeout(fn, 200));
const half = (deg) => Math.tan((deg * Math.PI) / 360);

export async function createStage({ engine, host }) {
  const main = document.querySelector('main');
  const narrow = () => innerWidth < NARROW;
  const own = await loadLayout(narrow() ? 'generic/ansi-60' : 'generic/ansi-75');
  let layout = own.layout;
  let ids = layout.keys.map((k) => k.id);
  const eased = { x: 0, y: 0 };
  const byPointer = new Map(); // pointer id: key index
  let board = null;
  let scene = null; // the one shown
  let rested = null; // the scene the board handed over to
  let ending = []; // scenes that are over and still have sheets
  let pose = null; // the camera as numbers for the whole canvas
  let from = null; // the pose the way began at; null: the board comes in where it belongs
  let begun = 0; // when it did; 0: with the next frame
  let dir = 0;
  let way = CHANGE; // ms the way takes
  let top = 0; // the canvas in the document, CSS pixels
  let laid = ''; // the kind of board the canvas was placed for
  let colours = null; // the key colours of the last frame
  let before = null; // the colours the new ones come out of
  host.hidden = true;

  // the GL board while it is the one that draws: a context lost for good leaves a flat board in its place
  const solid = () => (player.board?.kind === 'gl' ? board : null);
  const share = () => (motion.paused ? 1 : begun ? Math.min(1, (performance.now() - begun) / (!from ? ENTER : scene.passes ? PASS : way)) : 0);

  // The camera of `s` for the whole canvas: the same picture its view gives on a canvas of the slot's size.
  function goal(s) {
    const v = s.view(narrow());
    const r = s.slot.getBoundingClientRect();
    const c = host.getBoundingClientRect();
    const [w, h] = [r.width / c.width, r.height / c.height];
    return {
      yaw: v.yaw, pitch: v.pitch, tan: half(v.fov) / h, fit: v.fit * w, maxH: (v.maxH ?? 4) * h,
      x: ((r.left + r.width / 2 - c.left) / c.width) * 2 - 1 + v.anchor[0] * w,
      y: 1 - ((r.top + r.height / 2 - c.top) / c.height) * 2 + v.anchor[1] * h,
      top: v.top ?? CAP_TOP, at: s.offset?.() ?? 0,
    };
  }

  function aim(dt) {
    begun ||= performance.now();
    const t = share();
    const to = goal(scene);
    const k = motion.paused ? 1 : 1 - Math.exp(-dt / 260);
    eased.x = mix(eased.x, motion.paused ? 0 : lean.x, k);
    eased.y = mix(eased.y, motion.paused ? 0 : lean.y, k);
    board.mouse[0] = eased.x;
    board.mouse[1] = -eased.y;
    if (from && t < 1) {
      const e = ease(t);
      const swing = Math.sin(Math.PI * e) * (1 - e * 0.4);
      pose = Object.fromEntries(Object.keys(to).map((key) => [key, mix(from[key], to[key], e)]));
      pose.yaw -= swing * dir * 9;
      pose.pitch -= swing * 5;
      board.mouse[0] += Math.sin(Math.PI * t) * dir * mix(1.6, -1.6, t); // the crest that crosses the ground lights the caps too
    } else {
      const e = from ? 0 : (1 - t) ** 3;
      pose = { ...to, yaw: to.yaw + e * 9, pitch: to.pitch + e * 12, fit: to.fit * (1 - e * 0.08) };
    }
    const fade = from ? 1 : scene.passes ? 0 : smooth((performance.now() - begun) / 180);
    host.style.opacity = motion.paused ? 1 : fade;
    board.setView({ yaw: pose.yaw + eased.x * scene.sway, pitch: pose.pitch - eased.y * scene.sway * 0.7, fov: (Math.atan(pose.tan) * 360) / Math.PI, fit: pose.fit, maxH: pose.maxH, anchor: [pose.x, pose.y], top: pose.top });
    if (t === 1 && !(scene.passes && performance.now() - begun < CHANGE)) arrived();
  }

  function arrived() {
    player.fps = 0;
    if (scene.passes) queueMicrotask(rest); // not inside the frame that is being drawn
  }

  // The canvas is as high as the window. Where a page is higher than that, it lies over the slot and scrolls with it.
  function place() {
    if (!scene) return;
    const { slot, inside } = scene;
    const parent = inside ?? main.parentElement;
    if (host.parentElement !== parent) {
      if (inside) inside.prepend(host);
      else main.before(host);
    }
    const r = slot.getBoundingClientRect();
    const y = inside ? inside.getBoundingClientRect().top : -scrollY;
    const all = inside ? inside.offsetHeight : main.offsetHeight;
    laid = player.board?.kind;
    if (solid()) {
      host.style.cssText = '';
      const h = host.offsetHeight;
      top = Math.max(0, Math.min(r.bottom - y + BELOW, all) - h);
      host.style.top = `${top}px`;
    } else {
      // a flat board fills its canvas, so the canvas is the slot
      top = r.top - y;
      host.style.cssText = `left: ${r.left}px; top: ${top}px; width: ${r.width}px; height: ${r.height}px`;
    }
  }

  // true when `onKey` took the key that goes down or up
  function taken(key, down) {
    if (!scene?.onKey?.(ids[key], down)) return false;
    if (down) ring(key);
    return true;
  }

  function ring(key) {
    if (solid()) ambient.ring(...board.screenOf(key), ringColor(key));
  }

  // The colours on the way from the scene before: `rgb` itself when that is over.
  function blend(rgb) {
    const lead = scene.passes && scene.lead?.();
    if (lead && rgb && lead.length === rgb.length) {
      const k = smooth((performance.now() - begun) / PASS);
      return rgb.map((v, i) => mix(v, lead[i], k));
    }
    if (motion.paused) before = null;
    if (!before || !rgb || before.length !== rgb.length) return rgb;
    const k = smooth((performance.now() - begun) / RECOLOUR);
    if (k >= 1) {
      before = null;
      return rgb;
    }
    return rgb.map((v, i) => mix(before[i], v, k));
  }

  const player = createPlayer({
    engine, canvas: host.firstElementChild, layout, layoutText: own.text,
    intercept: (key) => ids[key] !== 'Tab' && taken(key, true), // Tab moves the focus: it paints nothing
    makeGL: (el, l, opts) => {
      board = createGLBoard(el, l, opts);
      return board;
    },
    onFrame: (rgb, dt, t) => {
      colours = rgb ? rgb.slice() : null;
      if (ambient.state.focusEl === scene.slot) ambient.push(rgb, player.playing ? dt : 400);
      if (solid()) aim(dt);
      for (const s of [scene, ...ending]) s.before?.(solid(), dt, t, share());
    },
    draw: (on, rgb, pressed) => {
      const shown = blend(rgb);
      if (on.kind !== 'gl') {
        drop(); // no sheets to lie down on a flat board: the scenes that are over give their previews back at once
        if (laid !== on.kind) place(); // the context was lost for good while the page is open
        on.draw(shown, pressed);
        return;
      }
      ending = ending.filter((s) => s.sheets(false).length);
      const sheets = [scene, ...ending].flatMap((s) => s.sheets?.(s === scene) ?? []);
      on.drawStack({ rgb: shown, pressed, at: [pose?.at ?? 0, 0] }, sheets);
    },
    onPress: (key, down, byVisitor) => {
      scene?.onPress?.(key, down);
      if (down && byVisitor) ring(key);
    },
  });

  // The colour the key shows, or cream for an unlit key.
  function ringColor(key) {
    const c = colours ? [0, 1, 2].map((i) => (colours[key * 3 + i] / 255) ** 2.2) : [0, 0, 0];
    const most = Math.max(...c);
    return most < 0.05 ? [RING, 0.8 * RING, 0.55 * RING] : c.map((v) => (v / most) * RING);
  }

  // ---- the pointer -----------------------------------------------------------------------------------------------------
  const keyUnder = (e) => (scene && !scene.passes && !e.target.closest?.(COVERS) && scene.slot.closest('.page, dialog').contains(e.target) ? solid()?.keyAt(e.clientX, e.clientY) ?? -1 : -1);
  const press = (key, down) => {
    if (key >= 0 && !taken(key, down)) player.press(key, down);
  };
  addEventListener('pointerdown', (e) => {
    if (e.button) return;
    const key = keyUnder(e);
    if (key < 0) return;
    byPointer.set(e.pointerId, key);
    press(key, true);
  });
  // A mouse held down plays the keys it runs over; a finger that moves is scrolling the page.
  addEventListener('pointermove', (e) => {
    if (e.pointerType === 'touch' || !scene) return;
    const key = keyUnder(e);
    scene.slot.closest('.page, dialog').style.cursor = key < 0 ? '' : 'pointer';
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

  // ---- scenes ----------------------------------------------------------------------------------------------------------
  function follow() {
    if (!scene) return;
    if (motion.paused) {
      drop();
      player.pause();
      if (scene.ghost) player.showStill();
      else player.showAt(STILL_AT);
      if (scene.passes) rest();
    } else {
      player.play();
    }
  }

  function drop() {
    for (const s of ending) s.drop();
    ending = [];
  }

  function end() {
    if (!scene) return;
    player.letGo();
    byPointer.clear();
    scene.slot.closest('.page, dialog').style.cursor = '';
    if (ambient.state.focusEl === scene.slot) ambient.focus(null);
    if (scene.sheets) ending.push(scene);
  }

  function rest() {
    if (!scene) return;
    end();
    drop();
    rested = scene.passes ? scene : null;
    scene = null;
    pose = null;
    player.sleep();
    host.hidden = true;
    if (host.parentElement !== main.parentElement) main.before(host);
    // the pages' own board again, when nobody waits for it: its legends take a while to print
    if (layout !== own.layout) later(() => { if (!scene) use(own); });
  }

  function use(board) {
    if (board.layout === layout) return;
    layout = board.layout;
    ids = layout.keys.map((k) => k.id);
    before = null;
    player.setLayout(layout, board.text);
  }

  // Plays the preset of the scene. A reactive one that plays itself starts on its still picture, with its presses under way; one that types starts dark.
  function start() {
    const { text, source, ghost, types } = scene;
    player.ghost = ghost;
    player.types = types;
    player.pause();
    player.setPreset(text, player.time, source);
    if (ghost && !types && player.reactive) player.showStill();
    follow();
  }

  // `moved`: how far the page has scrolled back for the new one, CSS pixels.
  function show(next, { dir: to = 0, moved = 0, takes = CHANGE } = {}) {
    if (next === scene) return;
    const was = scene;
    const oldTop = top - (was?.inside ? was.inside.scrollTop : scrollY + moved); // in the window
    end();
    ending = ending.filter((s) => s !== next);
    scene = next;
    use(next.on ?? own);
    host.hidden = false;
    place();
    // the board goes on from where it stands in the window, or from the page's own board that it handed over to
    from = null;
    if (was && pose) from = { ...pose, y: pose.y - ((oldTop - (top - (next.inside ? next.inside.scrollTop : scrollY))) / host.offsetHeight) * 2 };
    else if (rested?.slot.isConnected && solid()) from = goal(rested);
    before = was ? colours : rested?.lead?.() ?? null;
    if (next.on && next.on !== own) before = null; // another keyboard: its keys are not the same
    rested = null;
    begun = 0;
    dir = to;
    way = takes;
    if (!next.passes) ambient.focus(next.slot);
    player.fps = motion.paused ? 0 : 240;
    player.wake();
    if (next.passes && was) follow(); // on with the colours it has
    else start();
  }

  motion.subscribe(follow);
  const watch = new ResizeObserver(() => {
    if (!scene) return;
    place();
    player.repaint();
  });
  watch.observe(main);
  addEventListener('resize', () => place());

  return {
    player,
    /** The board of the pages: every scene but the detail's is drawn on it. */
    own,
    scene(o) {
      watch.observe(o.slot); // a page may give the board another place while it is open
      const s = {
        sway: 3, ghost: false, types: false, ...o, text: '', source: null,
        /** The preset; `source`: the layout file it was made on, or null. */
        set(text, source = null) {
          s.text = text;
          s.source = source;
          if (scene !== s) return;
          player.setPreset(text, player.time, source);
          if (motion.paused) follow(); // a still picture that shows it
        },
        show: (how) => show(s, how),
        /** Plays it from the start. */
        restart: () => { if (scene === s) start(); },
        /** Gets the preset ready, so that the scene can be shown at once. */
        study: () => { if (s.text && s.ghost) player.study(s.text); },
        /** Draws it on another keyboard than the pages' own: { layout, text }. */
        useBoard(board) {
          s.on = board;
          if (scene === s) use(board);
        },
        get shown() { return scene === s; },
      };
      return s;
    },
    rest,
    /** The page has a board of its own at the place of `s` (a scene, or the `slot`, `view`, `lead` and `offset` of one): the next scene starts there. */
    restAt(s) {
      if (!scene) rested = s;
    },
    get board() { return solid(); },
  };
}
