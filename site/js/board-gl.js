// WebGL2 keyboard: keycaps lit from below, light spilling onto the plate, a soft bloom.
// Interface shared with board-2d.js: { kind, resize, draw(rgb, pressed), setLayout, destroy }.
// createGLBoard returns null when WebGL2 is refused; the caller then falls back to the 2D board.

import { fitBoard } from './board-2d.js';
import { barJoins } from './space-bar.js';

const HEAD = '#version 300 es\nprecision highp float;\n';

const XF = `
uniform vec4 u_xf;
uniform vec2 u_res;
vec2 toClip(vec2 u) {
  vec2 px = u_xf.yz + u * u_xf.x;
  return vec2(px.x / u_res.x * 2.0 - 1.0, 1.0 - px.y / u_res.y * 2.0);
}
`;

const SDF = `
float sdBox(vec2 p, vec2 b, float r) {
  vec2 d = abs(p) - b + r;
  return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
}
`;

const LIGHT_VS = HEAD + XF + `
in vec2 a_c; in vec4 a_rect; in vec4 a_dyn;
out vec2 v_p; out vec2 v_half; out vec3 v_col;
void main() {
  vec2 hs = a_rect.zw * 0.5;
  vec2 e = hs + 0.7;
  vec2 q = (a_c * 2.0 - 1.0) * e;
  v_p = q; v_half = hs; v_col = a_dyn.rgb;
  gl_Position = vec4(toClip(a_rect.xy + hs + q), 0.0, 1.0);
}`;

const LIGHT_FS = HEAD + SDF + `
in vec2 v_p; in vec2 v_half; in vec3 v_col;
out vec4 o;
void main() {
  float d = sdBox(v_p, v_half - 0.08, 0.12);
  float g = exp(-max(d, 0.0) * 4.2) * (d < 0.0 ? 1.0 : 0.9);
  o = vec4(v_col * g, 1.0);
}`;

const QUAD_VS = HEAD + `
out vec2 v_uv;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  v_uv = p; gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

const BLUR_FS = HEAD + `
uniform sampler2D u_tex; uniform vec2 u_dir;
in vec2 v_uv; out vec4 o;
void main() {
  vec3 c = texture(u_tex, v_uv).rgb * 0.2270270270;
  c += texture(u_tex, v_uv + u_dir * 1.3846153846).rgb * 0.3162162162;
  c += texture(u_tex, v_uv - u_dir * 1.3846153846).rgb * 0.3162162162;
  c += texture(u_tex, v_uv + u_dir * 3.2307692308).rgb * 0.0702702703;
  c += texture(u_tex, v_uv - u_dir * 3.2307692308).rgb * 0.0702702703;
  o = vec4(c, 1.0);
}`;

const BG_FS = HEAD + SDF + `
uniform vec4 u_xf; uniform vec2 u_res; uniform vec2 u_size; uniform float u_pad; uniform float u_gain;
uniform sampler2D u_s; uniform sampler2D u_w;
in vec2 v_uv; out vec4 o;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  vec2 fc = v_uv * u_res;
  vec2 u = (vec2(fc.x, u_res.y - fc.y) - u_xf.yz) / u_xf.x;
  vec3 S = texture(u_s, v_uv).rgb * u_gain;
  vec3 Wd = texture(u_w, v_uv).rgb * u_gain;
  vec2 ctr = u_size * 0.5;
  vec2 hb = ctr + u_pad;
  float dc = sdBox(u - ctr, hb, 0.6);
  float aa = 1.0 / u_xf.x;
  float vig = length((v_uv - 0.5) * vec2(1.0, 1.4));
  vec3 desk = vec3(0.016, 0.021, 0.037) * (1.25 - vig * 0.8);
  desk += Wd * 1.25;
  desk *= 1.0 - 0.55 * exp(-max(dc, 0.0) * 1.6);
  float inside = 1.0 - smoothstep(-aa, aa, dc);
  float top = smoothstep(1.0, -1.0, (u.y - ctr.y) / hb.y);
  float rim = smoothstep(-0.26, -0.03, dc) * (1.0 - smoothstep(-0.03, 0.0, dc));
  vec3 plate = vec3(0.014, 0.016, 0.022) + vec3(0.012, 0.014, 0.02) * top;
  plate += vec3(0.075, 0.082, 0.1) * rim * (0.35 + 0.9 * top);
  plate += S * 1.05 + Wd * 0.55;
  plate += S * rim * 0.9;
  vec3 col = mix(desk, plate, inside);
  col += (hash(fc) - 0.5) / 160.0;
  o = vec4(col, 1.0);
}`;

const KEY_VS = HEAD + XF + `
in vec2 a_c; in vec4 a_rect; in vec4 a_uv; in vec4 a_dyn; in vec2 a_join;
out vec2 v_p; out vec2 v_half; out vec3 v_col; out float v_press; out vec4 v_cell; out vec2 v_q; out vec2 v_join;
void main() {
  vec2 hs = a_rect.zw * 0.5;
  vec2 q = (a_c * 2.0 - 1.0) * (hs + 0.03);
  v_p = q; v_half = hs; v_col = a_dyn.rgb; v_press = a_dyn.w; v_cell = a_uv; v_q = q; v_join = a_join;
  gl_Position = vec4(toClip(a_rect.xy + hs + q), 0.0, 1.0);
}`;

const KEY_FS = HEAD + SDF + `
uniform vec4 u_xf; uniform sampler2D u_atlas;
in vec2 v_p; in vec2 v_half; in vec3 v_col; in float v_press; in vec4 v_cell; in vec2 v_q; in vec2 v_join;
out vec4 o;
void main() {
  float aa = 0.9 / u_xf.x;
  // A slot of the space bar that touches its neighbour (v_join: left, right) has no gap and square corners
  // on that side: its rect is wider by the gap there, so the cap reaches the shared edge.
  float jside = v_p.x < 0.0 ? v_join.x : v_join.y;
  vec2 cap = v_half - 0.042;
  float d = sdBox(v_p, cap, mix(0.13, 0.0, jside));
  float cov = 1.0 - smoothstep(-aa, aa, d);
  if (cov <= 0.0) discard;
  float lum = dot(v_col, vec3(0.3, 0.59, 0.11));
  float L = clamp(lum * 2.6, 0.0, 1.0);
  vec3 off = vec3(0.105, 0.118, 0.145);
  vec3 offSide = vec3(0.045, 0.052, 0.07);
  float low = smoothstep(-0.5, 0.5, v_p.y / v_half.y);
  vec3 skirt = mix(offSide, v_col * (0.62 + 0.55 * low) + 0.03, smoothstep(0.0, 0.07, lum));
  vec2 tc = vec2(0.0, -0.045 + v_press * 0.03);
  // The face stops 0.13 short of the cap's sides, but not on a joined side.
  vec2 inset = vec2(mix(0.13, 0.0, v_join.x), mix(0.13, 0.0, v_join.y));
  vec2 th = cap - vec2((inset.x + inset.y) * 0.5, 0.12);
  vec2 fp = v_p - tc - vec2((inset.x - inset.y) * 0.5, 0.0);
  float dt = sdBox(fp, th, mix(0.1, 0.0, fp.x < 0.0 ? v_join.x : v_join.y));
  float top = 1.0 - smoothstep(-aa, aa, dt);
  float ty = clamp((v_p.y - tc.y) / th.y, -1.0, 1.0);
  vec3 face = off * (1.0 + 0.16 * (-ty)) + v_col * (0.34 + 0.18 * low);
  float edge = smoothstep(-0.07, 0.0, dt) * top;
  face += (vec3(0.05, 0.055, 0.07) + v_col * 0.12) * edge * smoothstep(0.2, -0.9, ty) * 1.6;
  face *= 1.0 - v_press * 0.28;
  vec2 cuv = (v_p - tc) / (v_half * 2.0) + 0.5;
  float la = texture(u_atlas, v_cell.xy + clamp(cuv, 0.0, 1.0) * v_cell.zw).a * top;
  vec3 dim = vec3(0.36, 0.39, 0.45) * 0.78;
  vec3 litInk = mix(v_col * 1.5, vec3(1.0), 0.5);
  face = mix(face, mix(dim, litInk, L), la * 0.92);
  vec3 c = mix(skirt, face, top);
  o = vec4(c, cov);
}`;

const BLOOM_FS = HEAD + `
uniform sampler2D u_s; uniform sampler2D u_w; uniform float u_gain;
in vec2 v_uv; out vec4 o;
void main() {
  vec3 b = texture(u_s, v_uv).rgb * 0.26 + texture(u_w, v_uv).rgb * 0.34;
  o = vec4(b * u_gain, 1.0);
}`;

function compile(gl, type, src) {
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) || 'shader');
  return s;
}

function program(gl, vs, fs) {
  const p = gl.createProgram();
  gl.attachShader(p, compile(gl, gl.VERTEX_SHADER, vs));
  gl.attachShader(p, compile(gl, gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) || 'link');
  const u = {};
  const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS);
  for (let i = 0; i < n; i++) {
    const info = gl.getActiveUniform(p, i);
    u[info.name] = gl.getUniformLocation(p, info.name);
  }
  return { p, u, a: (name) => gl.getAttribLocation(p, name) };
}

function legendAtlas(layout) {
  const CELL = 64;
  const cells = layout.keys.map((k) => ({ w: Math.max(8, Math.ceil(k.rect[2] * CELL)), h: Math.max(8, Math.ceil(k.rect[3] * CELL)) }));
  const AW = 2048;
  let x = 0;
  let y = 0;
  let rowH = 0;
  for (const c of cells) {
    if (x + c.w > AW) { x = 0; y += rowH; rowH = 0; }
    c.x = x; c.y = y; x += c.w; rowH = Math.max(rowH, c.h);
  }
  const AH = Math.max(64, y + rowH);
  const cv = document.createElement('canvas');
  cv.width = AW; cv.height = AH;
  const g = cv.getContext('2d');
  g.fillStyle = '#fff';
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  layout.keys.forEach((k, i) => {
    const c = cells[i];
    const label = k.label || '';
    const long = label.length > 3;
    g.font = `600 ${long ? 19 : 27}px Geist, system-ui, sans-serif`;
    g.fillText(label, c.x + c.w / 2, c.y + c.h / 2 + 1, c.w - 14);
  });
  return { canvas: cv, cells, AW, AH };
}

export function createGLBoard(canvas, layout, opts = {}) {
  const o = { pad: 0.55, margin: 8, gain: 1, lift: 0, ...opts };
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'low-power', preserveDrawingBuffer: false });
  if (!gl) return null;
  let progs;
  let lost = false;
  let corner;
  let rectBuf;
  let uvBuf;
  let dynBuf;
  let joinBuf;
  let emptyVao;
  let lightVao;
  let keyVao;
  let atlasTex;
  let dyn = new Float32Array(0);
  let n = 0;
  let cw = 0;
  let ch = 0;
  let dpr = 1;
  let tex = [];
  let fbo = [];
  let lw = 1;
  let lh = 1;

  function attr(prog, name, buf, size, divisor) {
    const loc = prog.a(name);
    if (loc < 0) return;
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, size, gl.FLOAT, false, 0, 0);
    gl.vertexAttribDivisor(loc, divisor);
  }

  // Every GL object: made once, and again when a lost context comes back (they die with it).
  function init() {
    progs = {
      light: program(gl, LIGHT_VS, LIGHT_FS),
      blur: program(gl, QUAD_VS, BLUR_FS),
      bg: program(gl, QUAD_VS, BG_FS),
      key: program(gl, KEY_VS, KEY_FS),
      bloom: program(gl, QUAD_VS, BLOOM_FS),
    };
    corner = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, corner);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW);
    rectBuf = gl.createBuffer();
    uvBuf = gl.createBuffer();
    dynBuf = gl.createBuffer();
    joinBuf = gl.createBuffer();
    emptyVao = gl.createVertexArray();
    atlasTex = gl.createTexture();
    lightVao = null;
    keyVao = null;
    tex = [];
    fbo = [];
    cw = 0; // the next draw sizes the targets again
    setLayout(layout);
  }

  function setLayout(l) {
    layout = l;
    n = l.keys.length;
    const rects = new Float32Array(n * 4);
    const uvs = new Float32Array(n * 4);
    const atlas = legendAtlas(l);
    const joins = barJoins(l);
    const joined = new Float32Array(n * 2);
    l.keys.forEach((k, i) => {
      // A joined side grows by the cap's gap (0.042), so the caps of the space bar meet with none.
      const [jl, jr] = joins[i];
      rects.set([k.rect[0] - (jl ? 0.042 : 0), k.rect[1], k.rect[2] + (jl ? 0.042 : 0) + (jr ? 0.042 : 0), k.rect[3]], i * 4);
      joined.set([jl ? 1 : 0, jr ? 1 : 0], i * 2);
      const c = atlas.cells[i];
      uvs.set([c.x / atlas.AW, c.y / atlas.AH, c.w / atlas.AW, c.h / atlas.AH], i * 4);
    });
    dyn = new Float32Array(n * 4);
    gl.bindBuffer(gl.ARRAY_BUFFER, rectBuf);
    gl.bufferData(gl.ARRAY_BUFFER, rects, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, uvBuf);
    gl.bufferData(gl.ARRAY_BUFFER, uvs, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, dynBuf);
    gl.bufferData(gl.ARRAY_BUFFER, dyn, gl.DYNAMIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, joinBuf);
    gl.bufferData(gl.ARRAY_BUFFER, joined, gl.STATIC_DRAW);
    gl.bindTexture(gl.TEXTURE_2D, atlasTex);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, atlas.canvas);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

    if (lightVao) gl.deleteVertexArray(lightVao);
    if (keyVao) gl.deleteVertexArray(keyVao);
    lightVao = gl.createVertexArray();
    gl.bindVertexArray(lightVao);
    attr(progs.light, 'a_c', corner, 2, 0);
    attr(progs.light, 'a_rect', rectBuf, 4, 1);
    attr(progs.light, 'a_dyn', dynBuf, 4, 1);
    keyVao = gl.createVertexArray();
    gl.bindVertexArray(keyVao);
    attr(progs.key, 'a_c', corner, 2, 0);
    attr(progs.key, 'a_rect', rectBuf, 4, 1);
    attr(progs.key, 'a_uv', uvBuf, 4, 1);
    attr(progs.key, 'a_dyn', dynBuf, 4, 1);
    attr(progs.key, 'a_join', joinBuf, 2, 1);
    gl.bindVertexArray(null);
  }

  function makeTarget() {
    const t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, lw, lh, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    const f = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, f);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    return { t, f };
  }

  function resize() {
    dpr = Math.min(window.devicePixelRatio || 1, 1.5);
    const w = canvas.clientWidth || canvas.width;
    const h = canvas.clientHeight || canvas.height;
    const scale = Math.min(1, Math.sqrt(1.6e6 / Math.max(1, w * h * dpr * dpr)));
    cw = Math.max(1, Math.round(w * dpr * scale));
    ch = Math.max(1, Math.round(h * dpr * scale));
    canvas.width = cw;
    canvas.height = ch;
    lw = Math.max(8, Math.ceil(cw / 4));
    lh = Math.max(8, Math.ceil(ch / 4));
    for (const x of tex) gl.deleteTexture(x);
    for (const x of fbo) gl.deleteFramebuffer(x);
    tex = [];
    fbo = [];
    for (let i = 0; i < 4; i++) {
      const r = makeTarget();
      tex.push(r.t);
      fbo.push(r.f);
    }
  }

  function bindTex(unit, t) {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, t);
  }

  function blur(src, dst, dx, dy) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo[dst]);
    gl.viewport(0, 0, lw, lh);
    gl.useProgram(progs.blur.p);
    bindTex(0, tex[src]);
    gl.uniform1i(progs.blur.u.u_tex, 0);
    gl.uniform2f(progs.blur.u.u_dir, dx / lw, dy / lh);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function draw(rgb, pressed) {
    if (lost || !n) return;
    if (!cw) resize();
    const f = fitBoard(layout, cw, ch, o.margin * dpr, o.pad, o.lift);
    for (let i = 0; i < n; i++) {
      dyn[i * 4] = rgb ? rgb[i * 3] / 255 : 0;
      dyn[i * 4 + 1] = rgb ? rgb[i * 3 + 1] / 255 : 0;
      dyn[i * 4 + 2] = rgb ? rgb[i * 3 + 2] / 255 : 0;
      dyn[i * 4 + 3] = pressed ? pressed[i] : 0;
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, dynBuf);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, dyn);
    gl.disable(gl.DEPTH_TEST);

    // 1. light map, additive
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo[0]);
    gl.viewport(0, 0, lw, lh);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE);
    gl.useProgram(progs.light.p);
    gl.uniform4f(progs.light.u.u_xf, f.s, f.ox, f.oy, 0);
    gl.uniform2f(progs.light.u.u_res, cw, ch);
    gl.bindVertexArray(lightVao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, n);
    gl.disable(gl.BLEND);

    // 2. small blur into 1, wide blur into 3 (0 -> 1 -> 2 is the small one, then 2 -> 3 -> 1 the wide one)
    gl.bindVertexArray(emptyVao);
    blur(0, 1, 1.2, 0);
    blur(1, 2, 0, 1.2);
    blur(2, 1, 3.2, 0);
    blur(1, 3, 0, 3.2);
    blur(3, 1, 6.5, 0);
    blur(1, 3, 0, 6.5);
    // small = tex[2], wide = tex[3]

    // 3. scene
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, cw, ch);
    gl.useProgram(progs.bg.p);
    bindTex(0, tex[2]);
    bindTex(1, tex[3]);
    gl.uniform1i(progs.bg.u.u_s, 0);
    gl.uniform1i(progs.bg.u.u_w, 1);
    gl.uniform4f(progs.bg.u.u_xf, f.s, f.ox, f.oy, 0);
    gl.uniform2f(progs.bg.u.u_res, cw, ch);
    gl.uniform2f(progs.bg.u.u_size, layout.size[0], layout.size[1]);
    gl.uniform1f(progs.bg.u.u_pad, o.pad);
    gl.uniform1f(progs.bg.u.u_gain, o.gain);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // 4. keycaps
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(progs.key.p);
    bindTex(2, atlasTex);
    gl.uniform1i(progs.key.u.u_atlas, 2);
    gl.uniform4f(progs.key.u.u_xf, f.s, f.ox, f.oy, 0);
    gl.uniform2f(progs.key.u.u_res, cw, ch);
    gl.bindVertexArray(keyVao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, n);

    // 5. bloom over everything, screen-style
    gl.bindVertexArray(emptyVao);
    gl.blendFunc(gl.ONE_MINUS_DST_COLOR, gl.ONE);
    gl.useProgram(progs.bloom.p);
    bindTex(0, tex[2]);
    bindTex(1, tex[3]);
    gl.uniform1i(progs.bloom.u.u_s, 0);
    gl.uniform1i(progs.bloom.u.u_w, 1);
    gl.uniform1f(progs.bloom.u.u_gain, o.gain);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.disable(gl.BLEND);
  }

  function destroy() {
    const ext = gl.getExtension('WEBGL_lose_context');
    if (ext) ext.loseContext();
  }

  try {
    init();
  } catch {
    return null;
  }
  // `onLost` / `onRestored` let the owner repaint or give up; the picture stays as it was while lost.
  canvas.addEventListener('webglcontextlost', (e) => {
    e.preventDefault();
    lost = true;
    if (o.onLost) o.onLost();
  });
  canvas.addEventListener('webglcontextrestored', () => {
    try {
      init();
    } catch {
      return; // still unusable: the owner's `onLost` timer gives up
    }
    lost = false;
    if (o.onRestored) o.onRestored();
  });
  return { kind: 'gl', resize, draw, setLayout, destroy, get lost() { return lost; } };
}
