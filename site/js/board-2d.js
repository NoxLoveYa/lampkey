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

export function createBoard2D(canvas, layout, opts = {}) {
  const ctx = canvas.getContext('2d');
  const o = { legends: false, pad: 0.5, margin: 0, lift: 0, background: null, ...opts };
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

  return { kind: '2d', resize, draw, setLayout(l) { layout = l; }, destroy() {} };
}
