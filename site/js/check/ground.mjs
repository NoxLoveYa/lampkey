// The background of both pages: it draws, and it is not flat, of one hue or without clean colour.

import { check } from './harness.mjs';

export const ground = (p) => p.ev(`(() => { const d = document.querySelector('#ground-canvas').dataset; return { state: d.state, frames: +d.frames, sample: (d.sample || '').split(',').reduce((n, v) => n + (+v || 0), 0) }; })()`);

// The ground as the screen shows it, with the page's content hidden: a grid of 8x5 block averages in Oklab.
// span: lightest minus darkest block; hue: the widest angle between two coloured blocks; chroma: of the most coloured block; calm: the smallest span of
// any full-height window three blocks wide or any band two blocks high (a flat third).
async function groundLook(p) {
  await p.ev(`(() => { const s = document.createElement('style'); s.id = 'ground-only'; s.textContent = 'body > :not(.ground, .grain) { visibility: hidden !important } body > :not(.ground, .grain) * { visibility: hidden !important }'; document.head.append(s); return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); })()`);
  const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png' });
  await p.ev(`document.querySelector('#ground-only').remove()`);
  return p.ev(`(async () => {
    const img = new Image();
    img.src = 'data:image/png;base64,${data}';
    await img.decode();
    const c = new OffscreenCanvas(400, 250);
    const g = c.getContext('2d');
    g.imageSmoothingQuality = 'high';
    g.drawImage(img, 0, 0, 400, 250);
    const px = g.getImageData(0, 0, 400, 250).data;
    const lin = (v) => ((v / 255 + 0.055) / 1.055) ** 2.4;
    const blocks = [];
    for (let row = 0; row < 5; row++) for (let col = 0; col < 8; col++) {
      const sum = [0, 0, 0];
      for (let y = row * 50; y < row * 50 + 50; y++) for (let x = col * 50; x < col * 50 + 50; x++) for (let k = 0; k < 3; k++) sum[k] += px[(y * 400 + x) * 4 + k];
      const [r, gr, b] = sum.map((v) => lin(v / 2500));
      const l = Math.cbrt(0.4122 * r + 0.5363 * gr + 0.0514 * b);
      const m = Math.cbrt(0.2119 * r + 0.6807 * gr + 0.1074 * b);
      const s = Math.cbrt(0.0883 * r + 0.2817 * gr + 0.6300 * b);
      const A = 1.978 * l - 2.4286 * m + 0.4506 * s;
      const B = 0.0259 * l + 0.7828 * m - 0.8087 * s;
      blocks.push({ row, col, L: 0.2105 * l + 0.7936 * m - 0.0041 * s, C: Math.hypot(A, B), h: (Math.atan2(B, A) * 180) / Math.PI });
    }
    const spanOf = (list) => Math.max(...list.map((q) => q.L)) - Math.min(...list.map((q) => q.L));
    const coloured = blocks.filter((q) => q.C > 0.03);
    const hue = Math.max(0, ...coloured.flatMap((a) => coloured.map((q) => { const d = Math.abs(a.h - q.h); return Math.min(d, 360 - d); })));
    const windows = [0, 1, 2, 3, 4, 5].map((i) => blocks.filter((q) => q.col >= i && q.col < i + 3)).concat([0, 1, 2, 3].map((i) => blocks.filter((q) => q.row === i || q.row === i + 1)));
    const round = (v) => Math.round(v * 1000) / 1000;
    return { span: round(spanOf(blocks)), hue: Math.round(hue), chroma: round(Math.max(...blocks.map((q) => q.C))), calm: round(Math.min(...windows.map(spanOf))) };
  })()`);
}

// What the ground must be, on both pages: light and dark, more than one hue (from rose to honey: a brown cloth has one) and
// clean colour where it is strongest (a beige or a grey-brown has none).
const LEAST_SPAN = 0.2;
const LEAST_HUE = 14;
const LEAST_CHROMA = 0.08;

// The one background canvas: it draws a rich picture, and the page keeps to 4 live WebGL contexts.
export async function backgroundOk(p, label) {
  // the canvas writes its frame count every 30 frames (and once at the first)
  await p.waitFor('the ground to draw', `(document.querySelector('#ground-canvas').dataset.frames || 0) >= 30`, 25000);
  const a = await ground(p);
  // one more picture, counted as it is drawn: without a GPU the next 30 can take longer than any sensible wait
  const drawn = await p.ev(`__site.ground`);
  await p.waitFor('the ground to go on drawing', `__site.ground > ${drawn}`, 25000);
  check(`${label}: the background canvas draws (WebGL, not the CSS fallback)`, a.state === 'live' && a.sample > 0, JSON.stringify(a));
  const s = await p.stats();
  check(`${label}: at most 4 live WebGL contexts`, s.contexts >= 1 && s.contexts <= 4, `${s.contexts}`);
  const look = await groundLook(p);
  check(`${label}: the ground is not flat`, look.span >= LEAST_SPAN && look.hue >= LEAST_HUE && look.chroma >= LEAST_CHROMA && look.calm >= LEAST_SPAN / 5, JSON.stringify(look));
}
