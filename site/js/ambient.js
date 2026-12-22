// The page light: the keyboard that is playing hands its dominant colours to the fluid ground (fluid.js).
// A player calls `ambient.push(rgb, dtMs)` with its frame; the colours are smoothed over about 1.5 s.
// `ambient.focus(el)` names the element the light comes from, so the ground's glow sits behind it.
// `ambient.ring(x, y, color)` sends a ring over the ground from a pressed key.

const TAU = 1500; // ms: the smoothing time of the colours
const HUES = 12;
const FALLBACK = [[0.38, 0.71, 0.98], [0.11, 0.91, 0.71], [0.18, 0.42, 1.0]]; // calm blues and teal: nothing lit yet

/** The 2-3 dominant colours of the lit keys of one frame (rgb bytes, key order) and how much of the board is lit. */
export function dominantColors(rgb, count = 3) {
  const bins = Array.from({ length: HUES + 1 }, () => ({ w: 0, r: 0, g: 0, b: 0 }));
  const keys = rgb.length / 3;
  let lit = 0;
  for (let i = 0; i < rgb.length; i += 3) {
    const r = rgb[i] / 255;
    const g = rgb[i + 1] / 255;
    const b = rgb[i + 2] / 255;
    const mx = Math.max(r, g, b);
    if (mx < 0.06) continue;
    lit++;
    const mn = Math.min(r, g, b);
    const sat = (mx - mn) / mx;
    let bin = HUES; // greys and whites
    if (sat > 0.18) {
      const d = mx - mn;
      let h = mx === r ? ((g - b) / d) % 6 : mx === g ? (b - r) / d + 2 : (r - g) / d + 4;
      if (h < 0) h += 6;
      bin = Math.floor(h * 2) % HUES;
    }
    const w = mx * (0.25 + sat);
    const t = bins[bin];
    t.w += w; t.r += r * w; t.g += g * w; t.b += b * w;
  }
  const ranked = bins.filter((t) => t.w > 0).sort((a, b) => b.w - a.w);
  const colors = [];
  for (const t of ranked) {
    if (colors.length >= count || t.w < ranked[0].w * 0.12) break;
    const m = Math.max(t.r, t.g, t.b) / t.w || 1;
    colors.push([t.r / t.w / m, t.g / t.w / m, t.b / t.w / m]); // brightest channel to 1: the hue, not the dimming
  }
  return { colors, lit: keys ? lit / keys : 0 };
}

const lerp = (a, b, k) => a + (b - a) * k;
const listeners = new Set();
const ringListeners = new Set();
const state = { colors: FALLBACK.map((c) => c.slice()), energy: 0.3, focusEl: null };
let target = { colors: FALLBACK, energy: 0.3 };
let sinceExtract = 1e9;

export const ambient = {
  state,
  /** Called every frame with the frame's key colours (or null for an empty board) and its time step. */
  push(rgb, dtMs) {
    const dt = Math.min(Math.max(dtMs, 1), 250);
    sinceExtract += dt;
    if (rgb && sinceExtract >= 120) {
      sinceExtract = 0;
      const { colors, lit } = dominantColors(rgb);
      if (colors.length) {
        const padded = colors.slice();
        while (padded.length < 3) padded.push(padded[padded.length % colors.length]);
        target = { colors: padded, energy: 0.3 + 0.7 * Math.min(1, lit * 2.2) };
      } else {
        target = { colors: FALLBACK, energy: 0.3 };
      }
    }
    const k = 1 - Math.exp(-dt / TAU);
    for (let i = 0; i < 3; i++) for (let c = 0; c < 3; c++) state.colors[i][c] = lerp(state.colors[i][c], target.colors[i][c], k);
    state.energy = lerp(state.energy, target.energy, k);
    for (const l of listeners) l(state);
  },
  /** The element the page light comes from; null for none. */
  focus(el) {
    state.focusEl = el;
  },
  /** A key went down at a point of the screen (CSS pixels); `color`: linear rgb, 0..1. */
  ring(x, y, color) {
    for (const l of ringListeners) l(x, y, color);
  },
  onRing(fn) {
    ringListeners.add(fn);
  },
  /** Runs `fn(state)` after every push. Returns the way to stop. */
  subscribe(fn) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
};
