// Drives one keyboard canvas: preview from the engine, draw loop, press easing, the visitor's own keys.
// Imports the engine only through the objects it is given (engine.preview / preview.render / preview.press).

import { createGLBoard } from './board-gl.js';
import { createBoard2D } from './board-2d.js';

export function reducedMotion() {
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

const typing = (el) => el && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName));

export function createPlayer({ engine, canvas, layout, layoutText, gl = true, fps = 40, legends = true, margin = 8, pad = 0.55, lift = 0, gain = 1, ghost = false, still = false, onFallback }) {
  let board = null;
  let preview = null;
  let presetText = '';
  let reactive = false;
  let t0 = performance.now();
  let tPaused = 0;
  let playing = false;
  let raf = 0;
  let last = 0;
  let visible = true;
  let lastUserPress = -1e9;
  let nextGhost = 0;
  let index = new Map();
  let pressed = new Float32Array(0);
  let target = new Uint8Array(0);
  let ghostRelease = [];
  let destroyed = false;
  let io;
  let ro;

  // A canvas that has given out a WebGL context never gives a 2D one: put a fresh element in its place.
  function freshCanvas() {
    const old = canvas;
    canvas = old.cloneNode(false);
    old.replaceWith(canvas);
    if (io) {
      io.unobserve(old);
      ro.unobserve(old);
      io.observe(canvas);
      ro.observe(canvas);
    }
  }

  function makeBoard() {
    if (board && board.destroy) board.destroy();
    board = null;
    if (gl && !still) board = createGLBoard(canvas, layout, { margin, pad, gain, lift });
    if (!board) {
      if (!canvas.getContext('2d')) freshCanvas();
      board = createBoard2D(canvas, layout, { legends, margin, pad, lift, background: '#04060d' });
    }
    board.resize();
  }

  function build() {
    if (preview) preview.free();
    preview = null;
    if (!presetText) return;
    preview = engine.preview(presetText, layoutText);
    index = new Map(layout.keys.map((k, i) => [k.id, i]));
    pressed = new Float32Array(layout.keys.length);
    target = new Uint8Array(layout.keys.length);
  }

  function frameAt(tMs, dt) {
    if (!preview) return;
    const rgb = preview.render(tMs);
    for (let i = 0; i < pressed.length; i++) {
      const goal = target[i];
      const rate = goal ? dt / 60 : dt / 140;
      pressed[i] = goal ? Math.min(1, pressed[i] + rate) : Math.max(0, pressed[i] - rate);
    }
    board.draw(rgb, pressed);
  }

  function now() {
    return playing ? performance.now() - t0 : tPaused;
  }

  function loop(ts) {
    raf = 0;
    if (destroyed || !playing) return;
    raf = requestAnimationFrame(loop);
    if (!visible || document.hidden) return;
    const dt = ts - last;
    if (dt < 1000 / fps - 2) return;
    last = ts;
    const t = now();
    if (ghost && reactive && t - lastUserPress > 5000 && t > nextGhost) {
      const i = Math.floor(Math.random() * layout.keys.length);
      press(i, true);
      ghostRelease.push([t + 140, i]);
      nextGhost = t + 700 + Math.random() * 600;
    }
    if (ghostRelease.length) {
      ghostRelease = ghostRelease.filter(([at, i]) => {
        if (t < at) return true;
        press(i, false);
        return false;
      });
    }
    try {
      frameAt(t, Math.min(dt, 80));
    } catch {
      /* a failed frame keeps the last picture */
    }
    if (board.kind === 'gl' && board.lost) fallback();
  }

  function fallback() {
    gl = false;
    makeBoard();
    if (onFallback) onFallback();
  }

  function press(i, down) {
    if (!preview || i == null || i < 0 || i >= target.length) return;
    if (!!target[i] === down) return;
    target[i] = down ? 1 : 0;
    preview.press(i, down);
  }

  const onKey = (down) => (e) => {
    if (e.repeat || e.ctrlKey || e.metaKey || e.altKey || typing(e.target) || !visible) return;
    const i = index.get(e.code);
    if (i === undefined) return;
    lastUserPress = now();
    press(i, down);
    if (!playing && still) return;
  };
  const kd = onKey(true);
  const ku = onKey(false);
  window.addEventListener('keydown', kd);
  window.addEventListener('keyup', ku);
  window.addEventListener('blur', () => target.fill(0));

  io = new IntersectionObserver((es) => { visible = es[es.length - 1].isIntersecting; }, { threshold: 0.05 });
  io.observe(canvas);
  ro = new ResizeObserver(() => {
    if (!board) return;
    board.resize();
    if (!playing) paintOnce();
  });
  ro.observe(canvas);

  function paintOnce() {
    try { frameAt(tPaused, 16); } catch { /* ignore */ }
  }

  const api = {
    get board() { return board; },
    get playing() { return playing; },
    get reactive() { return reactive; },
    setPreset(text, startAt = 0) {
      const old = presetText;
      presetText = text;
      try {
        build();
      } catch (e) {
        presetText = old;
        try { build(); } catch { /* old preset no longer builds: leave empty */ }
        throw e;
      }
      reactive = !!(preview && preview.needsInput);
      t0 = performance.now() - startAt;
      tPaused = startAt;
      nextGhost = startAt + 900;
      lastUserPress = -1e9;
      if (!playing) paintOnce();
    },
    setLayout(l, text) {
      layout = l;
      layoutText = text;
      board.setLayout(l);
      if (presetText) build();
      board.resize();
      if (!playing) paintOnce();
    },
    // a single still frame at tMs, drawn now
    showAt(tMs) {
      tPaused = tMs;
      paintOnce();
    },
    play() {
      if (playing || destroyed) return;
      t0 = performance.now() - tPaused;
      playing = true;
      last = 0;
      raf = requestAnimationFrame(loop);
    },
    pause() {
      if (!playing) return;
      tPaused = performance.now() - t0;
      playing = false;
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
    },
    press,
    destroy() {
      destroyed = true;
      api.pause();
      window.removeEventListener('keydown', kd);
      window.removeEventListener('keyup', ku);
      io.disconnect();
      ro.disconnect();
      if (preview) preview.free();
      if (board && board.destroy) board.destroy();
    },
  };

  makeBoard();
  return api;
}
