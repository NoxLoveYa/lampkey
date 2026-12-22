// The keyboard of the site drawn flat, where WebGL is refused or lost: the same pale body, matte caps and lowercase legends
// as board-gl.js, seen from straight above. Same interface.

import { drawLegend, isModifier } from './scene/legends.js';
import { barJoins } from './space-bar.js';

/** How far the body reaches past the keys, in key units. */
export const EDGE = 0.36;
const GAP = 0.08;
const CAP = [203, 201, 199];
const CAP_MODIFIER = [168, 171, 178];
const INK = '#4a4c54';

export function fitBoard(layout, cw, ch, margin = 0, lift = 0) {
  const [W, H] = layout.size;
  const s = Math.min((cw - 2 * margin) / (W + 2 * EDGE), (ch - 2 * margin) / (H + 2 * EDGE));
  return { s, ox: (cw - W * s) / 2, oy: (ch - H * s) / 2 + lift * ch };
}

// Light or dark print, whichever stands out more from the cap.
const light = (c) => c.reduce((sum, v, i) => sum + (v / 255) ** 2.2 * [0.2126, 0.7152, 0.0722][i], 0);
const legendOn = (cap) => (light(cap) < 0.185 ? '#ffffff' : light(cap) < 0.45 ? '#0c0d12' : INK);

const css = (c) => `rgb(${c.map(Math.round).join(' ')})`;

// A cap over a light of colour `c`: it takes the hue more than it gets brighter (as the shader's lamp shade does).
function tinted(cap, c) {
  const top = Math.max(...c);
  if (!top) return cap;
  const k = (top / 255) ** 0.55 * 0.8;
  return cap.map((v, i) => v + ((v * 0.35 + 150) * (c[i] / top) - v) * k);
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
    const metal = ctx.createLinearGradient(f.ox, f.oy, f.ox + W * f.s, f.oy + H * f.s);
    metal.addColorStop(0, '#b9c2d2');
    metal.addColorStop(0.6, '#8f96a6');
    metal.addColorStop(1, '#a08f95');
    ctx.save();
    ctx.shadowColor = 'rgb(0 0 0 / .55)';
    ctx.shadowBlur = 0.6 * f.s * dpr;
    ctx.shadowOffsetY = 0.22 * f.s * dpr;
    ctx.fillStyle = metal;
    ctx.beginPath();
    ctx.roundRect(f.ox - e, f.oy - e, W * f.s + 2 * e, H * f.s + 2 * e, 0.55 * f.s);
    ctx.fill();
    ctx.restore();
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
      ctx.fillStyle = lit ? css(c) : 'rgb(38 42 56 / .55)';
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
