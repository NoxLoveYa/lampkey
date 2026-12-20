// STUB of the engine API. The real file (the app's Rust effects compiled to wasm) replaces this one at merge.
// Same exports and behaviour contract: preview(presetText, layoutText) -> Preview, throws Error(message) when invalid.

function hex(c) {
  const m = /^#?([0-9a-f]{6})$/i.exec(String(c));
  const n = m ? parseInt(m[1], 16) : 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function gradient(colors, u) {
  const n = colors.length;
  if (n === 1) return colors[0];
  const x = (((u % 1) + 1) % 1) * n;
  const i = Math.floor(x);
  const f = x - i;
  const a = colors[i % n];
  const b = colors[(i + 1) % n];
  return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
}

function hsv(h, s, v) {
  const k = (n) => (n + h * 6) % 6;
  const f = (n) => v * (1 - s * Math.max(0, Math.min(k(n), 4 - k(n), 1)));
  return [f(5) * 255, f(3) * 255, f(1) * 255];
}

function parsePreset(text) {
  let p;
  try { p = JSON.parse(text); } catch { throw new Error('This file is not valid JSON.'); }
  if (!p || !Array.isArray(p.layers) || !p.layers.length) throw new Error('The preset has no layers.');
  for (const l of p.layers) if (!l.effect || typeof l.effect.type !== 'string') throw new Error('A layer has no effect.');
  return p;
}

export async function loadEngine() {
  return {
    validate(presetText) {
      try { parsePreset(presetText); return null; } catch (e) { return e.message; }
    },
    preview(presetText, layoutText) {
      const preset = parsePreset(presetText);
      let layout;
      try { layout = JSON.parse(layoutText); } catch { throw new Error('The layout file is not valid JSON.'); }
      const keys = layout.keys;
      const [W, H] = layout.size;
      const cx = keys.map((k) => (k.rect[0] + k.rect[2] / 2) / W);
      const cy = keys.map((k) => (k.rect[1] + k.rect[3] / 2) / H);
      const out = new Uint8Array(keys.length * 3);
      const rings = [];
      const fades = new Float32Array(keys.length).fill(-1e9);
      const held = new Uint8Array(keys.length);
      let lastT = 0;
      const layers = preset.layers.map((l) => {
        const e = l.effect;
        return {
          type: e.type,
          speed: e.speed || 1,
          dir: e.direction || 'right',
          colors: (e.colors && e.colors.length ? e.colors : ['#ffffff']).map(hex),
          paint: e.keys ? Object.fromEntries(Object.entries(e.keys).map(([k, v]) => [k, hex(v)])) : null,
        };
      });
      const ids = keys.map((k) => k.id);
      return {
        keyCount: keys.length,
        needsInput: layers.some((l) => l.type === 'ripple' || l.type === 'fade'),
        render(tMs) {
          lastT = tMs;
          const t = tMs / 1000;
          for (let i = out.length - 1; i >= 0; i--) out[i] = 0;
          for (let k = 0; k < keys.length; k++) {
            let r = 0, g = 0, b = 0;
            // layers[0] is the top layer: composite from the bottom up
            for (let li = layers.length - 1; li >= 0; li--) {
              const L = layers[li];
              let c = null;
              let a = 1;
              switch (L.type) {
                case 'static': c = gradient(L.colors, cx[k] * 0.999); if (L.colors.length === 1) c = L.colors[0]; break;
                case 'paint': c = L.paint && L.paint[ids[k]]; if (!c) a = 0; break;
                case 'wave': {
                  const d = L.dir === 'left' ? -1 : 1;
                  const x = L.dir === 'up' || L.dir === 'down' ? cy[k] * (L.dir === 'up' ? -1 : 1) : cx[k] * d;
                  c = gradient(L.colors, x * 0.9 - t * 0.22 * L.speed);
                  break;
                }
                case 'breathing': {
                  const v = 0.5 - 0.5 * Math.cos(t * 1.4 * L.speed);
                  const base = L.colors[0];
                  c = [base[0] * v, base[1] * v, base[2] * v];
                  break;
                }
                case 'spectrum': c = hsv(((t * 0.12 * L.speed) % 1 + 1) % 1, 1, 1); break;
                case 'ripple': {
                  let v = 0;
                  for (const r0 of rings) {
                    const age = (t - r0.t) * L.speed;
                    if (age < 0 || age > 1.6) continue;
                    const dx = (cx[k] - r0.x) * W;
                    const dy = (cy[k] - r0.y) * H;
                    const d = Math.hypot(dx, dy);
                    const edge = age * 7;
                    const w = Math.max(0, 1 - Math.abs(d - edge) / 1.1);
                    v = Math.max(v, w * (1 - age / 1.6));
                  }
                  if (held[k]) v = 1;
                  if (v > 0) { c = gradient([...L.colors].reverse(), 1 - v * 0.999); c = [c[0] * v, c[1] * v, c[2] * v]; } else a = 0;
                  break;
                }
                case 'fade': {
                  const age = t - fades[k];
                  const v = held[k] ? 1 : Math.max(0, 1 - age / 1.1);
                  if (v > 0) { const base = L.colors[0]; c = [base[0] * v, base[1] * v, base[2] * v]; } else a = 0;
                  break;
                }
                default: a = 0;
              }
              if (c && a) { r = c[0]; g = c[1]; b = c[2]; }
            }
            out[k * 3] = r; out[k * 3 + 1] = g; out[k * 3 + 2] = b;
          }
          return out;
        },
        press(i, down) {
          if (i < 0 || i >= keys.length) return;
          held[i] = down ? 1 : 0;
          const t = lastT / 1000;
          if (down) {
            rings.push({ t, x: cx[i], y: cy[i] });
            if (rings.length > 12) rings.shift();
          } else fades[i] = t;
          if (down) fades[i] = t + 1e6;
        },
        free() {},
      };
    },
  };
}
