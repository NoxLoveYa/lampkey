// The page ground: one fixed canvas, drawn at about 40 % of the screen's size and upscaled, at 30 fps at most.
// Deep navy (the app's base, hue 264), darker toward the edges. The colours of the playing keyboard (ambient.js)
// only light a soft pool under and behind the element the keyboard is in; the pool's rim turns to a cool navy
// light, so a dim warm colour never washes the page brown.
// Stops while the tab is hidden; under reduced motion it paints still frames (when the colours change);
// when WebGL is refused it leaves the CSS gradient of `.ground` in place and says so in `data-state`.

import { ambient } from './ambient.js';
import { reducedMotion } from './player.js';

// how bright the pool's core is: the one dial for the whole light
const GAIN = 1;
// the pool's strength below which the ground is idle, and how seldom it is repainted then
const IDLE_BELOW = 0.004;
const IDLE_MS = 500;

const VS = `#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

// The light is added in linear light and the sum encoded to sRGB, so the pool's core reads as light, not paint.
// Text sits on the dark part of the ground: the pool peaks under the focus element, where no text is.
const FS = `#version 300 es
precision highp float;
uniform vec2 u_res; uniform float u_t; uniform vec3 u_c0; uniform vec3 u_c1; uniform vec3 u_c2;
uniform float u_energy; uniform vec4 u_focus; uniform vec2 u_box;
out vec4 o;
float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
vec3 lin(vec3 c) { return pow(c, vec3(2.2)); }
// one soft lobe of the pool: a wide ellipse, its size the focus element's
float lobe(vec2 uv, vec2 c, vec2 r) { vec2 d = (uv - c) / r; return exp(-dot(d, d) * 1.6); }
// a hue at full strength, with a little of its saturation taken off (a pure LED colour is too loud as a ground)
vec3 tame(vec3 c) { c /= max(max(c.r, max(c.g, c.b)), 1e-3); float l = dot(c, vec3(0.2126, 0.7152, 0.0722)); return mix(vec3(l), c, 0.9); }
void main() {
  vec2 uv = gl_FragCoord.xy / u_res;
  float t = u_t;
  // the ground: the app's navy (#070d1b) in the middle, near black at the edges
  vec3 base = lin(vec3(0.0275, 0.051, 0.106));
  vec3 deep = lin(vec3(0.012, 0.020, 0.043));
  float v = length((uv - vec2(0.5, 0.58)) * vec2(0.9, 1.15));
  vec3 col = mix(base, deep, smoothstep(0.2, 0.85, v));

  // the pool: three lobes, one per board colour, spread along the element and drifting slowly
  vec2 f = u_focus.xy; vec2 b = max(u_box, vec2(0.08, 0.06));
  float s = u_focus.z * (0.55 + 0.45 * u_energy);
  vec2 r = b * vec2(0.5, 0.62);
  float l0 = lobe(uv, f + vec2(-0.38 * b.x + 0.05 * b.x * sin(t * 0.21), -0.10 * b.y), r);
  float l1 = lobe(uv, f + vec2(0.04 * b.x * sin(t * 0.17 + 2.0), -0.18 * b.y + 0.04 * b.y * sin(t * 0.13)), r * vec2(1.1, 0.9));
  float l2 = lobe(uv, f + vec2(0.38 * b.x + 0.05 * b.x * sin(t * 0.19 + 4.0), -0.10 * b.y), r);
  vec3 light = lin(tame(u_c0)) * l0 * 0.42 + lin(tame(u_c1)) * l1 * 0.3 + lin(tame(u_c2)) * l2 * 0.42;
  // the rim of the pool: a cool navy light a size wider, so its edge fades to blue, never to brown
  float halo = lobe(uv, f + vec2(0.0, -0.05 * b.y), b * vec2(1.35, 1.25));
  vec3 cool = lin(vec3(0.20, 0.30, 0.62));
  col += (light * u_focus.w + cool * halo * 0.07) * s;

  col = pow(col, vec3(1.0 / 2.2));
  // a fixed dither: the ground is the same picture frame after frame while nothing moves
  col += (hash(gl_FragCoord.xy) - 0.5) / 255.0;
  o = vec4(col, 1.0);
}`;

function compile(gl, type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) || 'shader');
  return s;
}

// The film grain over the ground: a small tile of grey noise, painted once at the screen's pixel size (one grain
// per device pixel: fine, not sandy) and tiled by CSS (.grain in site.css).
function paintGrain() {
  const el = document.querySelector('.grain');
  if (!el) return;
  const dpr = Math.min(Math.max(1, Math.round(window.devicePixelRatio || 1)), 3);
  const N = 128 * dpr;
  const c = document.createElement('canvas');
  c.width = c.height = N;
  const g = c.getContext('2d');
  const img = g.createImageData(N, N);
  for (let i = 0; i < img.data.length; i += 4) {
    const v = 128 + (Math.random() + Math.random() - 1) * 64;
    img.data[i] = img.data[i + 1] = img.data[i + 2] = v;
    img.data[i + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  el.style.backgroundImage = `url(${c.toDataURL('image/png')})`;
  el.style.backgroundSize = `${N / dpr}px ${N / dpr}px`;
}

export function startFluid(canvas) {
  paintGrain();
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'low-power', preserveDrawingBuffer: false });
  if (!gl) {
    canvas.dataset.state = 'css';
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
    canvas.dataset.state = 'css';
    return null;
  }

  const still = reducedMotion();
  const focus = { x: 0.5, y: 0.6, z: 0, w: 0.3, h: 0.2 };
  let raf = 0;
  let last = 0;
  let lastPaint = -Infinity;
  let clock = 0;
  let frames = 0;
  let lost = false;

  function size() {
    const w = Math.max(1, Math.round(innerWidth * 0.4));
    const h = Math.max(1, Math.round(innerHeight * 0.4));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
  }

  // Where the light stands: under the middle of the element and as wide as it, fading as it leaves the screen.
  function aim(dt) {
    const el = ambient.state.focusEl;
    let x = focus.x;
    let y = focus.y;
    let z = 0;
    let w = focus.w;
    let h = focus.h;
    if (el && el.isConnected) {
      const r = el.getBoundingClientRect();
      const vis = Math.max(0, Math.min(r.bottom, innerHeight) - Math.max(r.top, 0)) / Math.max(1, Math.min(r.height, innerHeight));
      x = (r.left + r.width / 2) / innerWidth;
      y = 1 - (r.top + r.height * 0.55) / innerHeight;
      w = r.width / 2 / innerWidth;
      h = r.height / 2 / innerHeight;
      z = Math.min(1, vis);
    }
    const k = 1 - Math.exp(-dt / 250);
    focus.x += (x - focus.x) * k;
    focus.y += (y - focus.y) * k;
    focus.z += (z - focus.z) * k;
    focus.w += (w - focus.w) * k;
    focus.h += (h - focus.h) * k;
  }

  function paint() {
    if (lost) return;
    const c = ambient.state.colors;
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.useProgram(prog);
    gl.uniform2f(u.u_res, canvas.width, canvas.height);
    gl.uniform1f(u.u_t, clock / 1000);
    gl.uniform3f(u.u_c0, c[0][0], c[0][1], c[0][2]);
    gl.uniform3f(u.u_c1, c[1][0], c[1][1], c[1][2]);
    gl.uniform3f(u.u_c2, c[2][0], c[2][1], c[2][2]);
    gl.uniform1f(u.u_energy, ambient.state.energy);
    // a small element (a preset card) gets a weaker pool than the hero's board
    gl.uniform4f(u.u_focus, focus.x, focus.y, focus.z, Math.min(1, 0.35 + focus.w * 1.4) * GAIN);
    gl.uniform2f(u.u_box, focus.w, focus.h);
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

  function loop(ts) {
    raf = 0;
    if (document.hidden || lost) return;
    raf = requestAnimationFrame(loop);
    const dt = ts - last;
    if (dt < 1000 / 30 - 2) return;
    last = ts;
    clock += Math.min(dt, 100);
    aim(Math.min(dt, 100));
    // With the focus faded out the pool shows nothing, whatever its colours: the ground is the same picture, so it
    // is repainted rarely (every glass panel over it re-blurs on each repaint).
    if (focus.z < IDLE_BELOW && ts - lastPaint < IDLE_MS) return;
    lastPaint = ts;
    paint();
  }

  function begin() {
    if (still) {
      size();
      aim(1e6);
      paint();
      return;
    }
    if (!raf && !document.hidden) {
      last = 0;
      raf = requestAnimationFrame(loop);
    }
  }

  // Still: repaint when the colours moved, at most once a second.
  let stillTimer = 0;
  if (still) {
    clock = 18000;
    ambient.subscribe(() => {
      if (stillTimer) return;
      stillTimer = setTimeout(() => { stillTimer = 0; aim(1e6); paint(); }, 1000);
    });
  }

  addEventListener('resize', () => { size(); paint(); }); // a resized canvas is cleared: no wait for the next frame
  document.addEventListener('visibilitychange', begin);
  canvas.addEventListener('webglcontextlost', (e) => {
    e.preventDefault();
    lost = true;
    cancelAnimationFrame(raf);
    raf = 0;
    canvas.dataset.state = 'css';
  });
  canvas.addEventListener('webglcontextrestored', () => {
    try {
      setup();
      lost = false;
      size();
      begin();
    } catch {
      canvas.dataset.state = 'css';
    }
  });
  size();
  begin();
  return { canvas, get frames() { return frames; } };
}
