// The weave over the ground: a tile of fine twill (light threads, dark gaps) that comes and goes in soft patches, with a
// little grain in it. Painted once, semi-transparent, at the screen's own pixel size (2 at most), and tiled by CSS (.grain).

const TILE = 256; // CSS pixels
const PITCH = 4; // CSS pixels from thread to thread: divides TILE, so the tile has no seam

/** Smooth noise that wraps around, 0..1, made of `cells` x `cells` random values. */
function patches(cells) {
  const v = Float32Array.from({ length: cells * cells }, Math.random);
  const at = (x, y) => v[(y % cells) * cells + (x % cells)];
  const ease = (t) => t * t * (3 - 2 * t);
  return (u, w) => {
    const x = Math.floor(u * cells);
    const y = Math.floor(w * cells);
    const fx = ease(u * cells - x);
    const fy = ease(w * cells - y);
    const top = at(x, y) * (1 - fx) + at(x + 1, y) * fx;
    const low = at(x, y + 1) * (1 - fx) + at(x + 1, y + 1) * fx;
    return top * (1 - fy) + low * fy;
  };
}

export function paintTexture(el) {
  if (!el) return;
  const dpr = Math.min(Math.max(1, Math.round(window.devicePixelRatio || 1)), 2);
  const n = TILE * dpr;
  const pitch = PITCH * dpr;
  const c = document.createElement('canvas');
  c.width = c.height = n;
  const g = c.getContext('2d');
  const img = g.createImageData(n, n);
  const broad = patches(4);
  const fine = patches(18);
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const i = (y * n + x) * 4;
      const phase = ((x + y) % pitch) / pitch;
      const thread = Math.cos(phase * Math.PI * 2); // 1 on a thread, -1 in a gap
      const strength = 0.35 + 0.65 * (0.6 * broad(x / n, y / n) + 0.4 * fine(x / n, y / n));
      const v = thread * strength + (Math.random() - 0.5) * 0.55;
      const light = v > 0;
      img.data[i] = light ? 205 : 0;
      img.data[i + 1] = light ? 222 : 1;
      img.data[i + 2] = light ? 255 : 10;
      img.data[i + 3] = Math.min(1, Math.abs(v)) * (light ? 20 : 74);
    }
  }
  g.putImageData(img, 0, 0);
  el.style.backgroundImage = `url(${c.toDataURL('image/png')})`;
  el.style.backgroundSize = `${TILE}px ${TILE}px`;
}
