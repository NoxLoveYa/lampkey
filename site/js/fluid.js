// The page ground: a slow domain-warped flow noise on one fixed canvas, drawn at about 40 % of the screen's size
// and upscaled, at 30 fps at most. Near-black navy where nothing glows; the colours of the playing keyboard
// (ambient.js) tint the flow, and a soft light stands behind the element the keyboard is in.
// Stops while the tab is hidden; under reduced motion it paints still frames (when the colours change);
// when WebGL is refused it leaves the CSS gradient of `.ground` in place and says so in `data-state`.

import { ambient } from './ambient.js';
import { reducedMotion } from './player.js';

const VS = `#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

// base: the app's navy (#070d1b). The flow adds at most a few percent of light: text stays AA on it.
const FS = `#version 300 es
precision highp float;
uniform vec2 u_res; uniform float u_t; uniform vec3 u_c0; uniform vec3 u_c1; uniform vec3 u_c2;
uniform float u_energy; uniform vec3 u_focus; uniform float u_aspect;
out vec4 o;
float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
  vec2 i = floor(p); vec2 f = fract(p); f = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
float fbm(vec2 p) {
  float s = 0.0; float a = 0.5;
  for (int i = 0; i < 4; i++) { s += a * noise(p); p = p * 2.03 + vec2(1.7, 9.2); a *= 0.5; }
  return s;
}
void main() {
  vec2 uv = gl_FragCoord.xy / u_res;
  vec2 p = vec2(uv.x * u_aspect, uv.y) * 1.35;
  float t = u_t;
  vec2 q = vec2(fbm(p + vec2(0.0, t * 0.05)), fbm(p + vec2(5.2, 1.3) - t * 0.04));
  vec2 r = vec2(fbm(p + 3.2 * q + vec2(1.7, 9.2) + t * 0.06), fbm(p + 3.2 * q + vec2(8.3, 2.8) - t * 0.05));
  float f = fbm(p + 3.0 * r);
  vec3 base = vec3(0.0275, 0.051, 0.106);
  float w0 = smoothstep(0.25, 0.95, q.x);
  float w1 = smoothstep(0.30, 0.95, r.y);
  float w2 = smoothstep(0.35, 0.90, f) * 0.8;
  vec3 flow = (u_c0 * w0 + u_c1 * w1 + u_c2 * w2) * (0.09 + 0.10 * u_energy);
  // the light of the keyboard: wide and low, a little brighter where the flow is
  vec2 d = (uv - u_focus.xy) * vec2(u_aspect, 1.0);
  float spot = exp(-dot(d * vec2(0.55, 1.15), d * vec2(0.55, 1.15)) * 3.2) * u_focus.z;
  vec3 mixc = (u_c0 * 0.5 + u_c1 * 0.3 + u_c2 * 0.2);
  vec3 col = base * (0.55 + 0.45 * smoothstep(0.0, 1.0, 1.15 - length((uv - 0.5) * vec2(1.0, 1.25))));
  col += flow;
  col += mixc * spot * (0.15 + 0.10 * u_energy) * (0.7 + 0.6 * f);
  col += (hash(gl_FragCoord.xy + t) - 0.5) / 160.0;
  o = vec4(col, 1.0);
}`;

function compile(gl, type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) || 'shader');
  return s;
}

// The film grain over the ground: a small tile of grey noise, painted once and tiled by CSS (.grain in site.css).
function paintGrain() {
  const el = document.querySelector('.grain');
  if (!el) return;
  const N = 160;
  const c = document.createElement('canvas');
  c.width = c.height = N;
  const g = c.getContext('2d');
  const img = g.createImageData(N, N);
  for (let i = 0; i < img.data.length; i += 4) {
    const v = 128 + (Math.random() + Math.random() - 1) * 90;
    img.data[i] = img.data[i + 1] = img.data[i + 2] = v;
    img.data[i + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  el.style.backgroundImage = `url(${c.toDataURL('image/png')})`;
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
  try {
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
  } catch {
    canvas.dataset.state = 'css';
    return null;
  }

  const still = reducedMotion();
  const focus = { x: 0.5, y: 0.6, z: 0 };
  let raf = 0;
  let last = 0;
  let clock = 0;
  let frames = 0;
  let lost = false;
  let dirty = true;

  function size() {
    const w = Math.max(1, Math.round(innerWidth * 0.4));
    const h = Math.max(1, Math.round(innerHeight * 0.4));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      dirty = true;
    }
  }

  // Where the light stands: behind the middle of the element, fading as it leaves the screen.
  function aim(dt) {
    const el = ambient.state.focusEl;
    let x = 0.5;
    let y = 0.6;
    let z = 0;
    if (el && el.isConnected) {
      const r = el.getBoundingClientRect();
      const vis = Math.max(0, Math.min(r.bottom, innerHeight) - Math.max(r.top, 0)) / Math.max(1, Math.min(r.height, innerHeight));
      x = (r.left + r.width / 2) / innerWidth;
      y = 1 - (r.top + r.height * 0.55) / innerHeight;
      z = Math.min(1, vis);
    }
    const k = 1 - Math.exp(-dt / 250);
    focus.x += (x - focus.x) * k;
    focus.y += (y - focus.y) * k;
    focus.z += (z - focus.z) * k;
  }

  function paint() {
    if (lost) return;
    const c = ambient.state.colors;
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.useProgram(prog);
    gl.uniform2f(u.u_res, canvas.width, canvas.height);
    gl.uniform1f(u.u_aspect, canvas.width / canvas.height);
    gl.uniform1f(u.u_t, clock / 1000);
    gl.uniform3f(u.u_c0, c[0][0], c[0][1], c[0][2]);
    gl.uniform3f(u.u_c1, c[1][0], c[1][1], c[1][2]);
    gl.uniform3f(u.u_c2, c[2][0], c[2][1], c[2][2]);
    gl.uniform1f(u.u_energy, ambient.state.energy);
    gl.uniform3f(u.u_focus, focus.x, focus.y, focus.z);
    gl.bindVertexArray(vao);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    frames++;
    canvas.dataset.frames = String(frames);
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

  addEventListener('resize', () => { size(); if (still) paint(); });
  document.addEventListener('visibilitychange', begin);
  canvas.addEventListener('webglcontextlost', (e) => {
    e.preventDefault();
    lost = true;
    canvas.dataset.state = 'css';
  });
  canvas.addEventListener('webglcontextrestored', () => {
    // the program died with the context: start again from the page
    location.reload();
  });
  size();
  begin();
  return { canvas, get frames() { return frames; } };
}
