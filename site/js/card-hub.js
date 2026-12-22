// The live previews of the presets grid, from ONE WebGL context: a shared off-screen board draws a card's frame
// and the frame is copied onto the card's own 2D canvas. A card has an engine preview only while it is on screen
// (and among the CAP cards nearest the middle of the screen); it gives the preview back when it leaves and keeps
// its last picture. One loop at 30 fps draws every live card. Without WebGL2 each card draws its own flat board.
// Keys the visitor types go to the card under the pointer or the focused card only.

import { createGLBoard } from './board-gl.js';
import { createBoard2D, EDGE } from './board-2d.js';
import { presetText } from './data.js';
import { ambient } from './ambient.js';
import { typing } from './player.js';
import { isSpaceSlot } from './space-bar.js';

const STILL_AT = 1100;
const CAP = 12; // cards that hold a preview (and move) at once; the other cards on screen get one still frame
const FRAME_MS = 1000 / 30;
const HUB_W = 560;
const LOOK = { margin: 10, legends: false };
const GHOST_AFTER = 5000;

// The key of each event.code. A 60 / 80 % board has the slots Space.1..5 and no Space: the Space key is the first slot,
// and the engine lights the whole bar for a press on any of them.
function keyIndex(layout) {
  const m = new Map(layout.keys.map((k, i) => [k.id, i]));
  const slot = layout.keys.findIndex((k) => isSpaceSlot(k.id));
  if (slot >= 0 && !m.has('Space')) m.set('Space', slot);
  return m;
}

function sizeFor(layout) {
  const [W, H] = layout.size;
  const s = (HUB_W - 2 * LOOK.margin) / (W + 2 * EDGE);
  return { w: HUB_W, h: Math.ceil((H + 2 * EDGE) * s + 2 * LOOK.margin) };
}

/**
 * @param {{ engine: any, base: string, layout: any, layoutText: string, paused: boolean, source?: (id: string) => Promise<string | null> }} o
 * `base` is the folder of the preset files (data.js). `source(id)` gives the layout file the preset was made on
 * (to fit its painted keys to the board shown), or null. Returns { add, setLayout, setPaused, suspend, stats }.
 */
export function createCardHub({ engine, base, layout, layoutText, paused, source = async () => null }) {
  const hub = document.createElement('canvas');
  let size = sizeFor(layout);
  hub.width = size.w;
  hub.height = size.h;
  const board = createGLBoard(hub, layout, { ...LOOK, quality: 'card', onRestored: () => live.forEach((c) => c.preview && frame(c, performance.now())) });
  if (board) board.setSize(size.w, size.h);

  const cards = new Map(); // element -> card
  const visible = new Set();
  const live = new Set();
  let index = keyIndex(layout);
  let raf = 0;
  let last = 0;
  let suspended = false;
  let hovered = null;
  let focused = null;
  let lead = null;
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
    }
    rebalance();
  }, { rootMargin: '60px 0px' });

  const middle = (c) => {
    const r = c.el.getBoundingClientRect();
    return Math.abs(r.top + r.height / 2 - innerHeight / 2);
  };

  function paint(card, rgb) {
    card.drawn = true;
    if (board && !board.lost) {
      if (card.flat) {
        // the flat board of a lost context left its own size and pixel ratio on the canvas
        card.flat = null;
        card.canvas.width = size.w;
        card.canvas.height = size.h;
        card.ctx.setTransform(1, 0, 0, 1, 0, 0);
      }
      board.draw(rgb, null);
      card.ctx.clearRect(0, 0, size.w, size.h);
      card.ctx.drawImage(hub, 0, 0);
    } else {
      if (!card.flat) card.flat = createBoard2D(card.canvas, layout, LOOK);
      card.flat.draw(rgb, null);
    }
  }

  function make(card, at) {
    if (card.preview) card.preview.free();
    card.preview = engine.preview(card.text, layoutText, card.src);
    card.el.dataset.live = '1';
    card.el.toggleAttribute('data-reactive', card.preview.needsInput);
    card.t0 = performance.now() - at;
    card.nextGhost = at + 900;
    card.lastUser = -1e9;
    card.release = [];
    card.down = new Set();
  }

  // One frame of a card at the clock time of now (or its still time when paused); a failed frame keeps the picture.
  function frame(card, now) {
    try {
      if (!card.preview || card.preview.stale) make(card, card.at);
      const t = paused ? STILL_AT : now - card.t0;
      card.at = t;
      if (!paused && card.preview.needsInput) ghost(card, t);
      const rgb = card.preview.render(t);
      if (card === lead) ambient.push(rgb, paused ? 400 : FRAME_MS);
      paint(card, rgb);
    } catch (e) {
      note('frame', e); // the next frame tries again with a fresh preview
    }
  }

  function ghost(card, t) {
    if (t - card.lastUser > GHOST_AFTER && t > card.nextGhost) {
      const i = Math.floor(Math.random() * layout.keys.length);
      if (!card.down.has(i)) { // a key the visitor holds is theirs to let go of
        press(card, i, true);
        card.release.push([t + 140, i]);
      }
      card.nextGhost = t + 700 + Math.random() * 600;
    }
    if (card.release.length) {
      card.release = card.release.filter(([at, i]) => {
        if (t < at) return true;
        press(card, i, false);
        return false;
      });
    }
  }

  function press(card, i, down) {
    if (!card.preview || (card.down.has(i) === down)) return;
    try {
      card.preview.press(i, down);
      if (down) card.down.add(i);
      else card.down.delete(i);
    } catch {
      /* a stale preview: the next frame makes a new one */
    }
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

  async function start(card) {
    const gen = ++card.gen;
    try {
      await load(card, gen);
    } catch (e) {
      note('load', e);
      return; // no file: the card stays as it is
    }
    if (gen !== card.gen || !live.has(card)) return;
    try {
      make(card, STILL_AT);
    } catch (e) {
      note('make', e);
      card.preview = null;
      return;
    }
    frame(card, performance.now());
    wake();
  }

  function stop(card) {
    card.gen++;
    if (card.preview) {
      try { card.preview.free(); } catch { /* the engine restarted: nothing to give back */ }
    }
    card.preview = null;
    card.down = new Set();
    delete card.el.dataset.live;
  }

  // A card on screen beyond CAP: one still frame, from a preview given back at once.
  async function drawStill(card) {
    card.drawn = true; // claimed, so the next rebalance does not start a second one
    const gen = card.gen;
    try {
      await load(card, gen);
      if (gen !== card.gen || live.has(card)) return; // the board changed, or the card went live and draws itself
      const pv = engine.preview(card.text, layoutText, card.src);
      try {
        paint(card, pv.render(STILL_AT));
      } finally {
        pv.free();
      }
    } catch (e) {
      note('still', e);
      card.drawn = false; // no file or a failed frame: the next rebalance tries again
    }
  }

  function rebalance() {
    if (suspended) return;
    const order = [...visible].filter((c) => !c.el.hidden && c.el.offsetParent !== null).sort((a, b) => middle(a) - middle(b));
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
    ambient.focus(lead ? lead.el : null);
  }

  // The order is by the middle of the screen: after a scroll a still card that is nearer takes a slot.
  let scrollTimer = 0;
  addEventListener('scroll', () => {
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(rebalance, 120);
  }, { passive: true });

  function tick(ts) {
    raf = 0;
    if (suspended || paused || document.hidden || !live.size) return;
    raf = requestAnimationFrame(tick);
    if (ts - last < FRAME_MS - 2) return;
    last = ts;
    const now = performance.now();
    lead = [...live].find((c) => c === hovered || c === focused) || lead;
    for (const c of live) if (c.preview) frame(c, now);
  }

  function wake() {
    if (!raf && !suspended && !paused && !document.hidden && live.size) {
      last = 0;
      raf = requestAnimationFrame(tick);
    }
  }

  // ---- the visitor's keys ----------------------------------------------------------------------------------------
  const target = () => hovered || focused;
  function releaseAll(card) {
    if (card) for (const i of [...card.down]) press(card, i, false);
  }
  function setHeld() {
    const t = target();
    if (held && held !== t) releaseAll(held);
    held = t;
    if (t) lead = t;
  }
  const onKey = (down) => (e) => {
    if (e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || typing(e.target) || e.target.closest?.('[role=listbox]') || suspended) return;
    const card = target();
    const i = index.get(e.code);
    if (!card || !card.preview || i === undefined) return;
    card.lastUser = card.at || 0;
    if (down) { // let go of the page's own presses: the release of one on the same key would end the visitor's
      for (const [, k] of card.release) press(card, k, false);
      card.release = [];
    }
    press(card, i, down);
    if (paused) frame(card, performance.now()); // a still grid shows the press at its still time
  };
  addEventListener('keydown', onKey(true));
  addEventListener('keyup', onKey(false));
  addEventListener('blur', () => live.forEach(releaseAll));
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) live.forEach(releaseAll);
    else wake();
  });

  return {
    /** What a stalled grid can say about itself: cards seen, cards holding a preview, the last quiet errors. */
    stats: () => ({ cards: cards.size, observed, visible: visible.size, live: live.size, suspended, paused, gl: !!board && !board.lost, errors: [...errors] }),
    /** A card: its element (hover and focus are read from it), its canvas and the preset id. */
    add(el, canvas, id) {
      canvas.width = size.w;
      canvas.height = size.h;
      const card = { el, canvas, ctx: canvas.getContext('2d'), id, text: null, src: null, preview: null, drawn: false, gen: 0, t0: 0, at: STILL_AT, release: [], down: new Set(), flat: null };
      cards.set(el, card);
      el.addEventListener('pointerenter', () => { hovered = card; setHeld(); });
      el.addEventListener('pointerleave', () => { if (hovered === card) hovered = null; setHeld(); });
      el.addEventListener('focusin', () => { focused = card; setHeld(); });
      el.addEventListener('focusout', () => { if (focused === card) focused = null; setHeld(); });
      io.observe(el);
    },
    // the board the grid is drawn on changes: every card sizes again and the live ones start over
    setLayout(l, text) {
      layout = l;
      layoutText = text;
      size = sizeFor(l);
      index = keyIndex(l);
      hub.width = size.w;
      hub.height = size.h;
      if (board) {
        board.setLayout(l);
        board.setSize(size.w, size.h);
      }
      for (const c of cards.values()) {
        c.canvas.width = size.w; // clears the picture
        c.canvas.height = size.h;
        c.flat = null;
        c.src = null;
        c.drawn = false;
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
      if (v) {
        for (const c of live) {
          if (!c.preview) continue;
          make(c, STILL_AT); // a clean still frame: a new preview, drawn at its still time
          frame(c, performance.now());
        }
      } else {
        const now = performance.now();
        for (const c of live) c.t0 = now - (c.at || STILL_AT);
        wake();
      }
    },
    // a dialog covers the grid: nothing moves behind it
    suspend(v) {
      suspended = v;
      if (v) {
        live.forEach(releaseAll);
      } else {
        rebalance();
        wake();
      }
    },
  };
}
