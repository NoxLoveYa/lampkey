// The keyboard of the site drawn flat, where WebGL is refused or lost: the same white case, plate, porcelain caps and
// lowercase legends as board-gl.js, seen from straight above. Same interface.

import { drawLegend, isModifier } from './scene/legends.js';
import { barJoins } from './space-bar.js';

/** How far the body reaches past the keys, in key units. */
export const EDGE = 0.36;
const GAP = 0.08;
// the app's light keyboard (crates/gui/src/draw/material.rs)
const CASE = ['#ffffff', '#e8e4de'];
const LIP = '#c6c0b6';
const PLATE = '#8f8981';
const CAP = [240, 237, 231];
const CAP_MODIFIER = [230, 224, 214];

export function fitBoard(layout, cw, ch, margin = 0, lift = 0) {
  const [W, H] = layout.size;
  const s = Math.min((cw - 2 * margin) / (W + 2 * EDGE), (ch - 2 * margin) / (H + 2 * EDGE));
  return { s, ox: (cw - W * s) / 2, oy: (ch - H * s) / 2 + lift * ch };
}

// Black or white print, whichever stands out more from the cap.
const light = (c) => c.reduce((sum, v, i) => sum + (v / 255) ** 2.2 * [0.2126, 0.7152, 0.0722][i], 0);
const legendOn = (cap) => (light(cap) < 0.179 ? '#ffffff' : '#000000');

const css = (c) => `rgb(${c.map(Math.round).join(' ')})`;

const smooth = (a, b, x) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
// The colour of a cap over a light `c`, as capColour in shaders.js: dim blue and red stay deep, dim orange and white fade
// into the porcelain.
function tinted(cap, c) {
  const top = Math.max(...c) / 255;
  if (!top) return cap;
  const own = c.map((v) => v / top);
  const pale = smooth(0.2, 0.42, light(own));
  const k = smooth(0, 0.25, top) * (1 - pale) + top ** 0.65 * pale;
  return cap.map((v, i) => v + (own[i] * top ** (0.6 - 0.25 * pale) - v) * k);
}

export function createBoard2D(canvas, layout, opts = {}) {
  const ctx = canvas.getContext('2d');
  const o = { legends: false, margin: 0, lift: 0, ...opts };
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

  function body(f) {
    const [W, H] = layout.size;
    const e = EDGE * f.s;
    const porcelain = ctx.createLinearGradient(0, f.oy - e, 0, f.oy + H * f.s + e);
    CASE.forEach((c, i) => porcelain.addColorStop(i, c));
    const slab = (fill, grow, y, radius) => {
      ctx.fillStyle = fill;
      ctx.beginPath();
      ctx.roundRect(f.ox - grow, f.oy - grow + y, W * f.s + 2 * grow, H * f.s + 2 * grow, radius);
      ctx.fill();
    };
    ctx.save();
    ctx.shadowColor = 'rgb(20 15 9 / .5)';
    ctx.shadowBlur = 0.6 * f.s * dpr;
    ctx.shadowOffsetY = 0.22 * f.s * dpr;
    slab(LIP, e, 0.09 * f.s, 0.55 * f.s);
    ctx.restore();
    slab(porcelain, e, 0, 0.55 * f.s);
    slab(PLATE, 0.07 * f.s, 0, 0.24 * f.s);
  }

  function draw(rgb, pressed) {
    if (!cw) resize();
    const f = fitBoard(layout, cw, ch, o.margin, o.lift);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cw, ch);
    body(f);
    const gap = Math.max(1, GAP * f.s);
    const rad = Math.max(1.5, 0.16 * f.s);
    const joins = barJoins(layout);
    layout.keys.forEach((k, i) => {
      // The slots of the space bar touch: no gap and a square corner on a joined side.
      const [jl, jr] = joins[i];
      const left = jl ? 0 : gap / 2;
      const x = f.ox + k.rect[0] * f.s + left;
      const y = f.oy + k.rect[1] * f.s + gap / 2;
      const w = k.rect[2] * f.s - left - (jr ? 0 : gap / 2);
      const h = k.rect[3] * f.s - gap;
      const radii = [jl ? 0 : rad, jr ? 0 : rad, jr ? 0 : rad, jl ? 0 : rad];
      const c = rgb ? [rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]] : [0, 0, 0];
      const lit = Math.max(...c) > 12;
      const sink = pressed ? pressed[i] * 0.05 * f.s : 0;
      // under the cap: its contact shadow, or the light in the gap
      ctx.fillStyle = lit ? css(c) : 'rgb(70 58 40 / .5)';
      ctx.beginPath();
      ctx.roundRect(x, y + 0.045 * f.s, w, h, radii);
      ctx.fill();
      const cap = tinted(isModifier(k.id) ? CAP_MODIFIER : CAP, c);
      ctx.fillStyle = css(cap);
      ctx.beginPath();
      ctx.roundRect(x, y + sink, w, h - 0.04 * f.s, radii);
      ctx.fill();
      if (!o.legends || f.s <= 24) return;
      ctx.fillStyle = legendOn(cap);
      ctx.strokeStyle = ctx.fillStyle;
      drawLegend(ctx, k.id.startsWith('Space') ? { id: 'Space' } : k, x + w / 2, y + sink + h / 2, 0.215 * f.s, w - 0.24 * f.s);
    });
  }

  return { kind: '2d', resize, draw, setLayout(l) { layout = l; }, destroy() {} };
}
