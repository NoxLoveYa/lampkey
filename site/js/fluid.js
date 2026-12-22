// The page ground: one fixed canvas of folded, lit sheets (fluid-shader.js), drawn at two thirds of the screen's size at most,
// 30 times a second, and smaller on a slow GPU. It drifts by itself, travels as the page scrolls, leans with the pointer
// and carries a ring from every key pressed on a board (ambient.ring).
// Text stays readable by itself: the ground reads the `data-calm` blocks of the page and dims behind them. The value is
// the brightest luminance allowed there; without one, a page gets `data-cap` of the canvas everywhere (CAP if unset).
// Stops while the tab is hidden and while motion is paused (motion.js); under reduced motion it paints still frames;
// when WebGL is refused it leaves the CSS sheets of `.ground` in place and says so in `data-state`.

import { ambient } from './ambient.js';
import { motion } from './motion.js';
import { paintTexture } from './texture.js';
import { VS, FS, MAX_RIPPLES, MAX_CALM } from './fluid-shader.js';

const CAP = 0.055; // small text keeps 4.5:1 on it, texture included
const START = 18; // s: the picture a page opens on
const FPS = 30;
const MAX_PIXELS = 9e5;
const SCALES = [0.64, 0.5, 0.36, 0.26];
const SLOW_MS = 48; // a mean frame gap over this, for SLOW_FRAMES frames, steps the scale down
const SLOW_FRAMES = 40;
const RING_LIFE = 3.2; // s

function compile(gl, type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) || 'shader');
  return s;
}

const linear = (v) => v ** 2.2;

// The weave takes a long task to paint: it waits until the first ground frame is on the screen and the page is idle.
function weave() {
  const run = () => paintTexture(document.querySelector('.grain'));
  requestAnimationFrame(() => (window.requestIdleCallback ? requestIdleCallback(run, { timeout: 2000 }) : setTimeout(run, 200)));
}

/** The `data-calm` blocks in page pixels, measured again when the page's size changes or `forget` is called. An open dialog hides the page: only its own blocks count then. */
function calmBlocks() {
  let blocks = null;
  const forget = () => { blocks = null; };
  new ResizeObserver(forget).observe(document.body);
  addEventListener('resize', forget);
  addEventListener('load', forget);
  const read = () => {
    const dialog = document.querySelector('dialog[open]');
    blocks ??= [...(dialog ?? document).querySelectorAll('[data-calm]')].map((el) => {
      const r = el.getBoundingClientRect();
      return { x: r.left + scrollX, y: r.top + scrollY, w: r.width, h: r.height, cap: Number(el.dataset.calm) || CAP };
    }).filter((b) => b.w && b.h);
    return blocks;
  };
  return { read, forget };
}

export function startFluid(canvas) {
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'low-power', preserveDrawingBuffer: false });
  const fallback = () => {
    canvas.dataset.state = 'css';
    document.documentElement.dataset.ground = 'css';
  };
  if (!gl) {
    fallback();
    weave();
    return null;
  }
  let prog;
  let u;
  let vao;
  // The program and its buffers die with the context: made again when a lost one comes back.
  function setup() {
    prog = gl.createProgram();
    gl.attachShader(prog, compile(gl, gl.VERTEX_SHADER, VS));
    gl.attachShader(prog, compile(gl, gl.FRAGMENT_SHADER, FS));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog) || 'link');
    u = {};
    for (let i = 0; i < gl.getProgramParameter(prog, gl.ACTIVE_UNIFORMS); i++) {
      const info = gl.getActiveUniform(prog, i);
      u[info.name] = gl.getUniformLocation(prog, info.name);
    }
    vao = gl.createVertexArray();
  }
  try {
    setup();
  } catch {
    fallback();
    weave();
    return null;
  }

  const cap = Number(canvas.dataset.cap) || CAP;
  const blocks = calmBlocks();
  const focus = { x: 0.5, y: 0.4, w: 0.3, h: 0.2, near: 0 };
  const mouse = { x: 0, y: 0, tx: 0, ty: 0 };
  const rings = [];
  const ripple = new Float32Array(MAX_RIPPLES * 4);
  const rippleCol = new Float32Array(MAX_RIPPLES * 3);
  const calm = new Float32Array(MAX_CALM * 4);
  const calmCap = new Float32Array(MAX_CALM);
  const tint = new Float32Array(9);
  let scroll = scrollY / innerHeight;
  let raf = 0;
  let last = 0;
  let clock = START;
  let frames = 0;
  let lost = false;
  let step = 0; // index in SCALES
  let gaps = 0;
  let gapCount = 0;

  function size() {
    const scale = Math.min(SCALES[step], Math.sqrt(MAX_PIXELS / (innerWidth * innerHeight)));
    const w = Math.max(1, Math.round(innerWidth * scale));
    const h = Math.max(1, Math.round(innerHeight * scale));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
  }

  // Where the board's light stands on the ground, fading as the board leaves the screen.
  function aim(dt) {
    const el = ambient.state.focusEl;
    const to = { ...focus, near: 0 };
    if (el && el.isConnected) {
      const r = el.getBoundingClientRect();
      to.near = Math.max(0, Math.min(r.bottom, innerHeight) - Math.max(r.top, 0)) / Math.max(1, Math.min(r.height, innerHeight));
      to.x = (r.left + r.width / 2) / innerWidth;
      to.y = 1 - (r.top + r.height * 0.55) / innerHeight;
      to.w = r.width / 2 / innerWidth;
      to.h = r.height / 2 / innerHeight;
    }
    const k = 1 - Math.exp(-dt / 0.25);
    for (const key of Object.keys(focus)) focus[key] += (to[key] - focus[key]) * k;
    scroll += (scrollY / innerHeight - scroll) * (1 - Math.exp(-dt / 0.09));
    const m = 1 - Math.exp(-dt / 0.6);
    mouse.x += (mouse.tx - mouse.x) * m;
    mouse.y += (mouse.ty - mouse.y) * m;
  }

  function setRings() {
    while (rings.length && clock - rings[0].at > RING_LIFE) rings.shift();
    ripple.fill(-1);
    const aspect = innerWidth / innerHeight;
    rings.forEach((r, i) => {
      ripple.set([(r.x / innerWidth - 0.5) * aspect, 0.5 - r.y / innerHeight, clock - r.at, 1], i * 4);
      rippleCol.set(r.color, i * 3);
    });
  }

  // The blocks on the screen, the ones nearest its middle when there are more than the shader takes.
  function setCalm() {
    calmCap.fill(0);
    const middle = scrollY + innerHeight / 2;
    blocks.read()
      .filter((b) => b.y + b.h > scrollY - 80 && b.y < scrollY + innerHeight + 80)
      .sort((a, b) => Math.abs(a.y + a.h / 2 - middle) - Math.abs(b.y + b.h / 2 - middle))
      .slice(0, MAX_CALM)
      .forEach((b, i) => {
        calm.set([(b.x + b.w / 2) / innerWidth, 1 - (b.y - scrollY + b.h / 2) / innerHeight, b.w / 2 / innerWidth, b.h / 2 / innerHeight], i * 4);
        calmCap[i] = b.cap;
      });
  }

  function paint() {
    if (lost) return;
    setRings();
    setCalm();
    ambient.state.colors.forEach((c, i) => tint.set(c.map(linear), i * 3));
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.useProgram(prog);
    gl.uniform2f(u.u_res, canvas.width, canvas.height);
    gl.uniform1f(u.u_t, clock);
    gl.uniform1f(u.u_scroll, scroll);
    gl.uniform2f(u.u_mouse, mouse.x, mouse.y);
    gl.uniform1f(u.u_cap, cap);
    gl.uniform3fv(u['u_tint[0]'], tint);
    gl.uniform1f(u.u_energy, ambient.state.energy);
    gl.uniform4f(u.u_focus, focus.x, focus.y, focus.w, focus.h);
    gl.uniform1f(u.u_near, focus.near);
    gl.uniform4fv(u['u_ripple[0]'], ripple);
    gl.uniform3fv(u['u_rippleCol[0]'], rippleCol);
    gl.uniform4fv(u['u_calm[0]'], calm);
    gl.uniform1fv(u['u_calmCap[0]'], calmCap);
    gl.bindVertexArray(vao);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    frames++;
    if (frames === 1 || frames % 30 === 0) canvas.dataset.frames = String(frames); // a write per frame is a style change per frame
    if (frames === 2) {
      // one read-back, once: the ground really has colour (a check reads `data-sample`)
      const px = new Uint8Array(4);
      gl.readPixels(canvas.width >> 1, canvas.height >> 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
      canvas.dataset.sample = `${px[0]},${px[1]},${px[2]}`;
    }
    canvas.dataset.state = 'live';
  }

  const active = () => !document.hidden && !lost && !motion.paused;

  function loop(ts) {
    raf = 0;
    if (!active()) return;
    raf = requestAnimationFrame(loop);
    const gap = ts - last;
    if (gap < 1000 / FPS - 2) return;
    last = ts;
    const dt = Math.min(gap, 100) / 1000;
    clock += dt;
    aim(dt);
    if (gap < 1000 && step < SCALES.length - 1) {
      gaps += gap;
      if (++gapCount === SLOW_FRAMES) {
        if (gaps / gapCount > SLOW_MS) {
          step++;
          size();
        }
        gaps = 0;
        gapCount = 0;
      }
    }
    paint();
  }

  // Still: one frame now, and one after a scroll or a `remeasure` (at most ten a second).
  let stillTimer = 0;
  function paintStill() {
    if (stillTimer) return;
    stillTimer = setTimeout(() => {
      stillTimer = 0;
      if (!motion.paused) return;
      aim(1e3);
      paint();
    }, 100);
  }

  function begin() {
    if (motion.paused) {
      rings.length = 0;
      paintStill();
      return;
    }
    if (!raf && active()) {
      last = 0;
      raf = requestAnimationFrame(loop);
    }
  }

  size();
  aim(1e3);
  paint();
  begin();
  weave();

  motion.subscribe(begin);
  ambient.onRing((x, y, color) => {
    if (motion.paused) return;
    if (rings.length === MAX_RIPPLES) rings.shift();
    rings.push({ x, y, color, at: clock });
  });
  addEventListener('scroll', () => { if (motion.paused) paintStill(); }, { passive: true });
  addEventListener('pointermove', (e) => {
    if (e.pointerType === 'touch') return;
    mouse.tx = (e.clientX / innerWidth) * 2 - 1;
    mouse.ty = 1 - (e.clientY / innerHeight) * 2;
  }, { passive: true });
  addEventListener('resize', () => { size(); paint(); }); // a resized canvas is cleared: no wait for the next frame
  document.addEventListener('visibilitychange', begin);
  canvas.addEventListener('webglcontextlost', (e) => {
    e.preventDefault();
    lost = true;
    cancelAnimationFrame(raf);
    raf = 0;
    fallback();
  });
  canvas.addEventListener('webglcontextrestored', () => {
    try {
      setup();
      lost = false;
      delete document.documentElement.dataset.ground;
      size();
      paint();
      begin();
    } catch {
      fallback();
    }
  });
  return {
    canvas,
    get frames() { return frames; },
    /** The text on the page moved without a change of the page's size (a dialog opened or scrolled). */
    remeasure() {
      blocks.forget();
      if (motion.paused) paintStill();
    },
  };
}
