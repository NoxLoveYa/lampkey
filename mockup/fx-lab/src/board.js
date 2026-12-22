'use strict';
// One keyboard on a canvas, drawn as the contact sheets draw it, after site/js/board-2d.js.

const CAP = [30, 30, 34];
const SLOT = /^Space\.(\d)$/;

// Per key: [joinLeft, joinRight], so the LEDs under one space bar touch.
function barJoins(layout) {
  const ids = new Set(layout.keys.map((k) => k.id));
  return layout.keys.map((k) => {
    const m = SLOT.exec(k.id);
    return m ? [ids.has(`Space.${Number(m[1]) - 1}`), ids.has(`Space.${Number(m[1]) + 1}`)] : [false, false];
  });
}

// An LED's light over the dark cap (screen blend).
const lit = (led, cap) => 255 - (((255 - cap) * (255 - led)) / 255 | 0);

function createBoard(layout, label, legends) {
  const canvas = document.createElement('canvas');
  const [width, height] = [layout.size[0] + 0.5, layout.size[1] + 0.5];
  canvas.style.aspectRatio = `${width} / ${height}`;
  canvas.setAttribute('role', 'img');
  canvas.setAttribute('aria-label', label);
  const ctx = canvas.getContext('2d');
  const joins = barJoins(layout);
  let last = [null, new Set()];

  function draw(rgb, down) {
    last = [rgb, down];
    const css = canvas.clientWidth;
    if (!css) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.round(css * dpr);
    const h = Math.round((w * height) / width);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const unit = w / width;
    const gap = unit * 0.06;
    ctx.clearRect(0, 0, w, h);
    const round = (x, y, rw, rh, radii, fill) => {
      ctx.fillStyle = fill;
      ctx.beginPath();
      ctx.roundRect(x, y, rw, rh, radii);
      ctx.fill();
    };
    round(0, 0, w, h, unit * 0.2, '#0e0e10');
    let shining = 0;
    layout.keys.forEach((key, i) => {
      const [kx, ky, kw, kh] = key.rect;
      const [left, right] = joins[i];
      const [r, g, b] = rgb ? [rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]] : [0, 0, 0];
      const x = (kx + 0.25) * unit + (left ? 0 : gap);
      const y = (ky + 0.25) * unit + gap;
      const cw = kw * unit - (left ? 0 : gap) - (right ? 0 : gap);
      const ch = kh * unit - 2 * gap;
      const radius = unit * 0.14;
      const radii = [left ? 0 : radius, right ? 0 : radius, right ? 0 : radius, left ? 0 : radius];
      // Light spills a little round the cap.
      if (r + g + b > 6) {
        shining++;
        round(x - gap, y - gap, cw + 2 * gap, ch + 2 * gap, radius, `rgb(${r} ${g} ${b} / 0.35)`);
      }
      round(x, y, cw, ch, radii, `rgb(${lit(r, CAP[0])} ${lit(g, CAP[1])} ${lit(b, CAP[2])})`);
      if (down.has(i)) {
        ctx.strokeStyle = '#fff';
        ctx.lineWidth = Math.max(1, unit * 0.05);
        ctx.beginPath();
        ctx.roundRect(x, y, cw, ch, radii);
        ctx.stroke();
      }
      if (legends && unit > 30) {
        ctx.fillStyle = 0.21 * r + 0.72 * g + 0.07 * b > 90 ? '#101014' : '#a6a6ae';
        ctx.font = `${Math.min(unit * 0.24, 15 * dpr)}px system-ui, sans-serif`;
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(key.label, x + cw / 2, y + ch / 2, cw - 4);
      }
    });
    canvas.dataset.lit = shining; // for check.mjs
  }

  // The key under a pointer event, or -1.
  function hit(event) {
    const box = canvas.getBoundingClientRect();
    const x = ((event.clientX - box.left) / box.width) * width - 0.25;
    const y = ((event.clientY - box.top) / box.height) * height - 0.25;
    return layout.keys.findIndex(({ rect: [kx, ky, kw, kh] }) => x >= kx && x < kx + kw && y >= ky && y < ky + kh);
  }

  new ResizeObserver(() => draw(...last)).observe(canvas);
  return { canvas, draw, hit };
}
