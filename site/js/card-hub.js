// The live previews of the presets grid, from ONE WebGL context: a shared off-screen board draws a card's frame
// and the frame is copied onto the card's own 2D canvas. A card has an engine preview (live.js) only while it is on
// screen (and among the CAP cards nearest the middle of the screen); it gives the preview back when it leaves and keeps
// its last picture. One loop at 30 fps draws every live card. Without WebGL2 each card draws its own flat board.
// The card under the pointer leans toward it, and a reactive one is played by the pointer as it runs over the keys.
// Keys the visitor types go to the card under the pointer or the focused card only.

import { createGLBoard } from './board-gl.js';
import { createBoard2D } from './board-2d.js';
import { presetText } from './data.js';
import { ambient } from './ambient.js';
import { createLive, keyIndex } from './live.js';
import { operates, typing } from './player.js';

const CAP = 12; // cards that hold a preview (and move) at once; the other cards on screen get one still frame
const PICTURES = 36; // cards off screen that keep their last picture; one seen longer ago is drawn again when it comes back
const TRIES = 3; // times a card asks for a file that does not come
const FRAME_MS = 1000 / 30;
const WIDTHS = [840, 520]; // pixels of a card's picture; the second where the first is too slow
const SLOW_MS = 60; // a mean frame gap over this, over SLOW_FRAMES frames, takes it
const SLOW_FRAMES = 20;
/** How a card's picture is seen: the detail's board starts from there. */
export const VIEW = { yaw: -9, pitch: 55, fov: 24, fit: 0.93, maxH: 0.86, anchor: [0, 0.01] };
const LEAN = { yaw: 9, pitch: 7, fit: 0.03 }; // what the pointer adds to VIEW
const FLAT = { margin: 14, legends: false };

/** A picture as high as the board needs, seen from VIEW. */
function sizeFor(layout, w) {
  const [W, D] = layout.size.map((v) => v + 0.72);
  const rad = Math.PI / 180;
  const across = W * Math.cos(VIEW.yaw * rad) + D * Math.sin(-VIEW.yaw * rad);
  const up = (D * Math.cos(VIEW.yaw * rad) + W * Math.sin(-VIEW.yaw * rad)) * Math.sin(VIEW.pitch * rad) + 0.6;
  return { w, h: Math.ceil(w * ((up / across) * VIEW.fit + 0.075)) };
}

/**
 * @param {{ engine: any, base: string, layout: any, layoutText: string, paused: boolean, source?: (id: string) => Promise<string | null> }} o
 * `base` is the folder of the preset files (data.js). `source(id)` gives the layout file the preset was made on
 * (to fit its painted keys to the board shown), or null. Returns { add, setLayout, setPaused, suspend, stats }.
 */
export function createCardHub({ engine, base, layout, layoutText, paused, source = async () => null }) {
  const hub = document.createElement('canvas');
  let width = 0; // index in WIDTHS
  let size = sizeFor(layout, WIDTHS[width]);
  const board = createGLBoard(hub, layout, { view: VIEW, legends: false, quality: 'card', onRestored: () => live.forEach((c) => draw(c, 0)) });
  if (board) board.setSize(size.w, size.h);

  const cards = new Map(); // element -> card
  const visible = new Set();
  const live = new Set();
  let index = keyIndex(layout);
  let raf = 0;
  let last = 0;
  let gaps = [];
  let suspended = true; // until the page is shown
  let hovered = null;
  let focused = null;
  let lead = null; // the card that lights the ground
  let held = null; // the card the pressed keys belong to

  // What went wrong quietly (a failed file, a failed frame): the last few, for a stalled page to show.
  const errors = [];
  const note = (where, e) => {
    errors.push(`${where}: ${e && e.message ? e.message : e}`);
    if (errors.length > 5) errors.shift();
  };
  let observed = 0; // intersection callbacks so far

  const io = new IntersectionObserver((es) => {
    observed++;
    for (const e of es) {
      const card = cards.get(e.target);
      if (!card) continue;
      if (e.isIntersecting) visible.add(card);
      else visible.delete(card);
      card.seen = e.time;
    }
    rebalance();
    forget();
  }, { rootMargin: '60px 0px' });

  /** The canvas of a card that has no picture: next to no memory, and the room of one. */
  function blank(card) {
    card.drawn = false;
    card.flat = null;
    card.canvas.width = 1;
    card.canvas.height = 1;
    card.canvas.style.setProperty('--picture', `${size.w} / ${size.h}`);
  }

  function forget() {
    const away = [...cards.values()].filter((c) => c.drawn && !visible.has(c)).sort((a, b) => b.seen - a.seen);
    for (const c of away.slice(PICTURES)) {
      c.gen++; // a still picture on its way is dropped
      blank(c);
    }
  }

  const middle = (c) => {
    const r = c.el.getBoundingClientRect();
    return Math.abs(r.top + r.height / 2 - innerHeight / 2);
  };

  const viewOf = ({ lean: { x, y, k } }) => (k < 0.004 ? VIEW : { ...VIEW, yaw: VIEW.yaw + x * k * LEAN.yaw, pitch: VIEW.pitch - y * k * LEAN.pitch, fit: VIEW.fit + k * LEAN.fit });

  function paint(card, rgb, pressed) {
    card.drawn = true;
    if (board && !board.lost) {
      if (card.flat || card.canvas.width !== size.w || card.canvas.height !== size.h) {
        // the flat board of a lost context left its own size and pixel ratio on the canvas
        card.flat = null;
        card.canvas.width = size.w;
        card.canvas.height = size.h;
      }
      const view = viewOf(card);
      if (view !== VIEW) board.setView(view);
      board.draw(rgb, pressed);
      if (view !== VIEW) board.setView(VIEW);
      card.ctx.setTransform(1, 0, 0, 1, 0, 0);
      card.ctx.clearRect(0, 0, size.w, size.h);
      card.ctx.drawImage(hub, 0, 0);
    } else {
      if (!card.flat) card.flat = createBoard2D(card.canvas, layout, FLAT);
      card.flat.draw(rgb, pressed);
    }
  }

  // One frame of a card, `dt` ms after the last (0: a still one); a failed frame keeps the picture.
  function draw(card, dt) {
    if (!card.live) return;
    try {
      const { lean } = card;
      const k = 1 - Math.exp(-dt / 130);
      lean.k += ((card === hovered && !paused ? 1 : 0) - lean.k) * k;
      lean.x += (lean.tx - lean.x) * k;
      lean.y += (lean.ty - lean.y) * k;
      const rgb = card.live.frame(dt);
      card.rgb = rgb;
      if (card === lead && ambient.state.focusEl === card.el) ambient.push(rgb, dt || 400);
      paint(card, rgb, card.live.pressed);
    } catch (e) {
      note('frame', e);
    }
  }

  // A card that cannot be drawn says so, instead of staying blank. `tries`: how many of TRIES are used up.
  function fail(card, tries) {
    card.fails = tries;
    if (card.note) return;
    card.note = document.createElement('small');
    card.note.className = 'pcard__fail';
    card.note.textContent = 'Preview unavailable';
    card.canvas.after(card.note);
  }

  function mend(card) {
    card.fails = 0;
    card.note?.remove();
    card.note = null;
  }

  // The files a card draws from: its preset and the board the preset was made on (the page caches each board's file).
  // A board change meanwhile (`gen`) drops the answer: it was for the old board.
  async function load(card, gen) {
    const text = card.text ?? await presetText(base, card.id);
    const src = card.src ?? await source(card.id).catch(() => null);
    if (gen === card.gen) {
      card.text = text;
      card.src = src;
    }
  }

  const createFor = (card) => {
    const made = createLive({ engine, text: card.text, layout, layoutText, source: card.src });
    card.el.toggleAttribute('data-reactive', made.reactive);
    return made;
  };

  async function start(card) {
    const gen = ++card.gen;
    try {
      await load(card, gen);
    } catch (e) {
      note('load', e);
      if (gen !== card.gen) return;
      live.delete(card); // its slot is free, and the next rebalance asks again
      fail(card, card.fails + 1);
      return;
    }
    if (gen !== card.gen || !live.has(card)) return;
    try {
      card.live = createFor(card);
      card.el.dataset.live = '1';
      mend(card);
    } catch (e) {
      note('make', e);
      fail(card, TRIES); // the engine refuses it: the same answer every time
      return;
    }
    draw(card, 0);
    wake();
  }

  function stop(card) {
    card.gen++;
    if (card.live) card.live.free();
    card.live = null;
    delete card.el.dataset.live;
  }

  // A card on screen beyond CAP: one still frame, from a preview given back at once.
  async function drawStill(card) {
    card.drawn = true; // claimed, so the next rebalance does not start a second one
    const gen = card.gen;
    try {
      await load(card, gen);
      if (gen !== card.gen || live.has(card)) return; // the board changed, or the card went live and draws itself
      const still = createFor(card);
      try {
        paint(card, still.frame(0), null);
        mend(card);
      } finally {
        still.free();
      }
    } catch (e) {
      note('still', e);
      if (gen !== card.gen) return;
      card.drawn = false; // no file or a failed frame: the next rebalance tries again
      fail(card, card.fails + 1);
    }
  }

  function rebalance() {
    if (suspended) return;
    const order = [...visible].filter((c) => c.fails < TRIES && !c.el.hidden && c.el.offsetParent !== null).sort((a, b) => middle(a) - middle(b));
    const want = new Set(order.slice(0, CAP));
    for (const c of [...live]) {
      if (want.has(c)) continue;
      live.delete(c);
      stop(c);
    }
    for (const c of want) {
      if (live.has(c)) continue;
      live.add(c);
      start(c);
    }
    for (const c of order) if (!want.has(c) && !c.drawn) drawStill(c);
    lead = order.find((c) => c === hovered || c === focused) || order[0] || null;
    shine();
  }

  // The lead card lights the ground, unless another board of the page does and no card is pointed at.
  function shine() {
    const now = ambient.state.focusEl;
    if (!now || cards.has(now) || (lead && lead === hovered)) ambient.focus(lead ? lead.el : null);
  }

  // The order is by the middle of the screen: after a scroll a still card that is nearer takes a slot.
  let scrollTimer = 0;
  addEventListener('scroll', () => {
    clearTimeout(scrollTimer);
    if (!suspended) scrollTimer = setTimeout(rebalance, 120);
  }, { passive: true });

  // A smaller picture where the GPU cannot keep up: every card changes size with its next frame.
  function keepUp(gap) {
    if (width === WIDTHS.length - 1 || gap > 1000) return;
    gaps.push(gap);
    if (gaps.length < SLOW_FRAMES) return;
    const mean = gaps.reduce((a, b) => a + b) / gaps.length;
    gaps = [];
    if (mean > SLOW_MS) resize(++width);
  }

  function resize(step) {
    size = sizeFor(layout, WIDTHS[step]);
    if (board) board.setSize(size.w, size.h);
    for (const c of cards.values()) {
      if (live.has(c) || !c.drawn || c.flat) continue;
      const old = createImageBitmap(c.canvas);
      const { gen } = c;
      old.then((picture) => {
        if (live.has(c) || gen !== c.gen) return;
        c.canvas.width = size.w;
        c.canvas.height = size.h;
        c.ctx.drawImage(picture, 0, 0, size.w, size.h);
      }).catch(() => {});
    }
  }

  function tick(ts) {
    raf = 0;
    if (suspended || paused || document.hidden || !live.size) return;
    raf = requestAnimationFrame(tick);
    const gap = ts - last;
    if (gap < FRAME_MS - 2) return;
    if (last) keepUp(gap);
    last = ts;
    for (const c of live) draw(c, Math.min(gap, 80));
  }

  function wake() {
    if (!raf && !suspended && !paused && !document.hidden && live.size) {
      last = 0;
      raf = requestAnimationFrame(tick);
    }
  }

  // Every live card goes on, or rests on its still picture.
  function follow() {
    for (const c of live) {
      if (!c.live) continue;
      if (paused) {
        c.lean.k = 0;
        c.live.rest();
        draw(c, 0);
      } else {
        c.live.resume();
      }
    }
    wake();
  }

  // ---- the visitor's keys and pointer ------------------------------------------------------------------------------
  const target = () => hovered || focused;
  function setHeld() {
    const t = target();
    if (held && held !== t && held.live) held.live.release();
    held = t;
    if (t) lead = t;
    shine();
  }

  function press(card, key, down) {
    if (!card.live) return;
    card.live.press(key, down, paused);
    if (paused) draw(card, 0); // a still grid shows the press
    if (!down || !board || board.lost || paused) return;
    board.setView(viewOf(card));
    const [x, y] = board.screenOf(key, card.canvas);
    board.setView(VIEW);
    ambient.ring(x, y, [0.3, 0.62, 0.9]);
  }

  const keyed = new Map(); // event.code -> [card, key]: its keyup goes where the press went
  addEventListener('keydown', (e) => {
    if (e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || typing(e.target) || operates(e) || e.target.closest?.('[role=listbox]') || suspended) return;
    const card = target();
    const key = index.get(e.code);
    if (!card || key === undefined) return;
    keyed.set(e.code, [card, key]);
    press(card, key, true);
  });
  addEventListener('keyup', (e) => {
    const was = keyed.get(e.code);
    if (keyed.delete(e.code)) press(...was, false);
  });
  const releaseAll = () => live.forEach((c) => c.live && c.live.release());
  addEventListener('blur', releaseAll);
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) releaseAll();
    else wake();
  });

  // The pointer over a card: the board leans to it, and a reactive preset has the key under it pressed.
  function point(card, e) {
    if (e.pointerType === 'touch' || paused || !board || board.lost) return;
    const r = card.canvas.getBoundingClientRect();
    card.lean.tx = Math.max(-1, Math.min(1, ((e.clientX - r.left) / r.width) * 2 - 1));
    card.lean.ty = Math.max(-1, Math.min(1, ((e.clientY - r.top) / r.height) * 2 - 1));
    if (!card.live || !card.live.reactive) return;
    board.setView(viewOf(card));
    const key = board.keyAt(e.clientX, e.clientY, card.canvas);
    board.setView(VIEW);
    if (key === card.under) return;
    if (card.under >= 0) card.live.press(card.under, false, false);
    card.under = key;
    if (key >= 0) card.live.press(key, true, false);
  }

  function leave(card) {
    if (hovered === card) hovered = null;
    if (card.under >= 0 && card.live) card.live.press(card.under, false, false);
    card.under = -1;
    setHeld();
  }

  return {
    /** What a stalled grid can say about itself: cards seen, cards holding a preview, the last quiet errors. */
    stats: () => ({ cards: cards.size, observed, visible: visible.size, live: live.size, suspended, paused, width: size.w, gl: !!board && !board.lost, errors: [...errors] }),
    /** A card: its element (hover and focus are read from it), its canvas and the preset id. */
    add(el, canvas, id) {
      const card = { el, canvas, ctx: canvas.getContext('2d'), id, text: null, src: null, live: null, drawn: false, gen: 0, fails: 0, note: null, flat: null, seen: 0, under: -1, lean: { x: 0, y: 0, tx: 0, ty: 0, k: 0 } };
      blank(card);
      cards.set(el, card);
      el.addEventListener('pointerenter', () => { hovered = card; setHeld(); });
      el.addEventListener('pointermove', (e) => point(card, e));
      el.addEventListener('pointerleave', () => leave(card));
      el.addEventListener('focusin', () => { focused = card; setHeld(); });
      el.addEventListener('focusout', () => { if (focused === card) focused = null; setHeld(); });
      io.observe(el);
    },
    // the board the grid is drawn on changes: every card sizes again and the live ones start over
    setLayout(l, text) {
      layout = l;
      layoutText = text;
      size = sizeFor(l, WIDTHS[width]);
      index = keyIndex(l);
      if (board) {
        board.setLayout(l);
        board.setSize(size.w, size.h);
      }
      for (const c of cards.values()) {
        blank(c);
        c.src = null;
        mend(c);
        c.under = -1;
        c.gen++; // answers still on their way were for the old board
        if (live.has(c)) {
          stop(c);
          start(c);
        }
      }
      rebalance(); // the cards on screen that hold no preview draw a still frame again
    },
    setPaused(v) {
      paused = v;
      if (!suspended) follow();
    },
    // the detail covers the grid, or the page is left: nothing moves and no preview is held; the cards keep their pictures
    suspend(v) {
      suspended = v;
      if (v) {
        for (const c of live) stop(c);
        live.clear();
        clearTimeout(scrollTimer);
        hovered = null;
        focused = null;
        held = null;
        if (cards.has(ambient.state.focusEl)) ambient.focus(null);
      } else {
        rebalance();
        wake();
      }
    },
    /** Draws the still picture of the first cards one by one while nobody looks, so that none is blank when the page is shown. */
    async prepare(idle) {
      for (const c of [...cards.values()].filter((c) => !c.el.hidden).slice(0, CAP)) {
        await idle();
        if (!suspended) return;
        if (!c.drawn) await drawStill(c);
      }
    },
  };
}
