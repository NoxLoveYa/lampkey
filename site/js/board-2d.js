// Flat 2D board: still fallback, list thumbnails, the app window's keyboard. Same interface as board-gl.js.

import { barJoins } from './space-bar.js';

const PLATE = '#040508';
const KEY_OFF = '#1a1d24';
const KEY_SIDE = '#0d0f15';
const KEY_INK = '#9ba2ae';

export function fitBoard(layout, cw, ch, margin = 0, pad = 0.5, lift = 0) {
  const [W, H] = layout.size;
  const s = Math.min((cw - 2 * margin) / (W + 2 * pad), (ch - 2 * margin) / (H + 2 * pad));
  return { s, ox: (cw - W * s) / 2, oy: (ch - H * s) / 2 + lift * ch, pad };
}

function luma(r, g, b) {
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

// `rgb(...)` of a mix of two [r, g, b] byte colours, k of b.
const mix = (a, b, k) => `rgb(${(a[0] + (b[0] - a[0]) * k) | 0} ${(a[1] + (b[1] - a[1]) * k) | 0} ${(a[2] + (b[2] - a[2]) * k) | 0})`;
const LIT_SIDE = [11, 13, 19];
const LIT_TOP = [24, 27, 35];

export function createBoard2D(canvas, layout, opts = {}) {
  const ctx = canvas.getContext('2d');
  // look: 'flat' (the app's own keyboard: caps painted in the key colour) or 'lit' (dark caps, the key colour as
  // light around and through them, like the WebGL board, for the small boards on the page)
  const o = { legends: false, pad: 0.5, margin: 0, lift: 0, background: null, look: 'flat', ...opts };
  let glow = null;
  let cw = 0;
  let ch = 0;
  let dpr = 1;

  function resize() {
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    cw = canvas.clientWidth || canvas.width;
    ch = canvas.clientHeight || canvas.height;
    canvas.width = Math.max(1, Math.round(cw * dpr));
    canvas.height = Math.max(1, Math.round(ch * dpr));
  }

  function draw(rgb, pressed) {
    if (!cw) resize();
    const f = fitBoard(layout, cw, ch, o.margin, o.pad, o.lift);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cw, ch);
    if (o.background) {
      ctx.fillStyle = o.background;
      ctx.fillRect(0, 0, cw, ch);
    }
    const [W, H] = layout.size;
    ctx.fillStyle = PLATE;
    ctx.beginPath();
    ctx.roundRect(f.ox - f.pad * f.s, f.oy - f.pad * f.s, (W + 2 * f.pad) * f.s, (H + 2 * f.pad) * f.s, Math.max(3, 0.4 * f.s));
    ctx.fill();
    if (o.look === 'lit') {
      drawLit(f, rgb, pressed);
      return;
    }
    const gap = Math.max(1, 0.07 * f.s);
    const rad = Math.max(2, 0.14 * f.s);
    const keys = layout.keys;
    const joins = barJoins(layout);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      // The slots of the space bar touch: no gap and a square corner on a joined side.
      const [jl, jr] = joins[i];
      const gl = jl ? 0 : gap / 2;
      const gr = jr ? 0 : gap / 2;
      const x = f.ox + k.rect[0] * f.s + gl;
      const y = f.oy + k.rect[1] * f.s + gap / 2;
      const w = k.rect[2] * f.s - gl - gr;
      const h = k.rect[3] * f.s - gap;
      const radii = [jl ? 0 : rad, jr ? 0 : rad, jr ? 0 : rad, jl ? 0 : rad];
      const r = rgb ? rgb[i * 3] : 0;
      const g = rgb ? rgb[i * 3 + 1] : 0;
      const b = rgb ? rgb[i * 3 + 2] : 0;
      const lit = r + g + b > 6;
      const sink = pressed && pressed[i] ? pressed[i] * 0.05 * f.s : 0;
      ctx.fillStyle = lit ? `rgb(${(r * 0.55) | 0} ${(g * 0.55) | 0} ${(b * 0.55) | 0})` : KEY_SIDE;
      ctx.beginPath();
      ctx.roundRect(x, y + sink, w, h, radii);
      ctx.fill();
      const edge = Math.max(1, 0.06 * f.s);
      ctx.fillStyle = lit ? `rgb(${r | 0} ${g | 0} ${b | 0})` : KEY_OFF;
      ctx.beginPath();
      ctx.roundRect(x, y + sink, w, h - edge, radii);
      ctx.fill();
      if (o.legends && f.s > 16) {
        ctx.fillStyle = lit ? (luma(r, g, b) > 0.55 ? '#0b0e14' : '#ffffff') : KEY_INK;
        ctx.font = `600 ${Math.max(8, Math.min(0.3 * f.s, 13))}px Geist, system-ui, sans-serif`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(k.label, x + w / 2, y + sink + (h - edge) / 2, w - 4);
      }
    }
  }

  // The key light: every lit key's colour drawn a little larger than its cap into a quarter-size canvas, laid on
  // the plate blurred (without canvas filters it still shows as a coloured rim round the cap); then dark caps
  // tinted by their colour, the top face a step lighter.
  function drawLit(f, rgb, pressed) {
    const keys = layout.keys;
    const gap = Math.max(1, 0.08 * f.s);
    const rad = Math.max(2, 0.13 * f.s);
    if (rgb) {
      const q = 4;
      glow ??= document.createElement('canvas');
      const gw = Math.max(1, Math.ceil(cw / q));
      const gh = Math.max(1, Math.ceil(ch / q));
      if (glow.width !== gw || glow.height !== gh) { glow.width = gw; glow.height = gh; }
      const g = glow.getContext('2d');
      g.setTransform(1 / q, 0, 0, 1 / q, 0, 0);
      g.clearRect(0, 0, cw, ch);
      const grow = 0.1 * f.s;
      for (let i = 0; i < keys.length; i++) {
        const r = rgb[i * 3];
        const gg = rgb[i * 3 + 1];
        const b = rgb[i * 3 + 2];
        if (r + gg + b <= 6) continue;
        const k = keys[i].rect;
        g.fillStyle = `rgb(${r} ${gg} ${b})`;
        g.fillRect(f.ox + k[0] * f.s - grow, f.oy + k[1] * f.s - grow, k[2] * f.s + 2 * grow, k[3] * f.s + 2 * grow);
      }
      ctx.save();
      ctx.globalCompositeOperation = 'lighter';
      ctx.filter = `blur(${Math.max(2, 0.22 * f.s).toFixed(1)}px)`;
      ctx.globalAlpha = 0.85;
      ctx.drawImage(glow, 0, 0, cw, ch);
      ctx.restore();
    }
    const joins = barJoins(layout);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      // The slots of the space bar touch: no gap, no inset and a square corner on a joined side.
      const [jl, jr] = joins[i];
      const gl = jl ? 0 : gap / 2;
      const gr = jr ? 0 : gap / 2;
      const x = f.ox + k.rect[0] * f.s + gl;
      const y = f.oy + k.rect[1] * f.s + gap / 2;
      const w = k.rect[2] * f.s - gl - gr;
      const h = k.rect[3] * f.s - gap;
      const c = rgb ? [rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]] : [0, 0, 0];
      const sink = pressed && pressed[i] ? pressed[i] * 0.04 * f.s : 0;
      ctx.fillStyle = mix(LIT_SIDE, c, 0.38);
      ctx.beginPath();
      ctx.roundRect(x, y + sink, w, h, [jl ? 0 : rad, jr ? 0 : rad, jr ? 0 : rad, jl ? 0 : rad]);
      ctx.fill();
      const e = Math.max(1, 0.09 * f.s);
      const el = jl ? 0 : e;
      const er = jr ? 0 : e;
      const re = Math.max(1.5, rad - e * 0.5);
      ctx.fillStyle = mix(LIT_TOP, c, 0.2);
      ctx.beginPath();
      ctx.roundRect(x + el, y + sink + e * 0.55, w - el - er, h - 2.1 * e, [jl ? 0 : re, jr ? 0 : re, jr ? 0 : re, jl ? 0 : re]);
      ctx.fill();
    }
  }

  return { kind: '2d', resize, draw, setLayout(l) { layout = l; }, destroy() {} };
}
