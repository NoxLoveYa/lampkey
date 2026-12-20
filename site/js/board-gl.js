// WebGL2 keyboard on a transparent canvas: a dark plate with a hairline rim, keycaps with a dished top,
// side walls and a contact shadow, and the key colour showing as light from under and around the caps
// (an edge glow, the legend shining through, a soft wash on the plate). Tone mapped, with no bloom pass, so
// legends stay crisp and a saturated colour never clips to white.
// Interface shared with board-2d.js: { kind, resize, draw(rgb, pressed), setLayout, destroy }, plus setSize(w, h)
// for a board that draws into an off-screen canvas (see card-hub.js).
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
float maxc(vec3 c) { return max(c.r, max(c.g, c.b)); }
`;

// Key light into the light map: additive, one soft box per key.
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

// The plate, its shadow on the page and the haze of key light around it. Premultiplied output: the haze has
// rgb no larger than alpha, so it adds light to the page behind the canvas without a hard edge.
const PLATE_FS = HEAD + SDF + `
uniform vec4 u_xf; uniform vec2 u_res; uniform vec2 u_size; uniform float u_pad; uniform float u_gain;
uniform sampler2D u_s; uniform sampler2D u_w;
in vec2 v_uv; out vec4 o;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  vec2 fc = v_uv * u_res;
  vec2 u = (vec2(fc.x, u_res.y - fc.y) - u_xf.yz) / u_xf.x;
  vec3 S = texture(u_s, v_uv).rgb * u_gain;
  vec3 W = texture(u_w, v_uv).rgb * u_gain;
  vec2 ctr = u_size * 0.5;
  vec2 hb = ctr + u_pad;
  float dc = sdBox(u - ctr, hb, 0.55);
  float aa = 1.0 / u_xf.x;
  float inside = 1.0 - smoothstep(-aa, aa, dc);
  float top = smoothstep(1.0, -1.0, (u.y - ctr.y) / hb.y);

  // plate: near black, a little lighter at the back edge, a hairline light along the rim
  vec3 plate = mix(vec3(0.006, 0.008, 0.013), vec3(0.020, 0.023, 0.033), top);
  float band = (1.0 - smoothstep(0.0, 0.05, -dc)) * step(dc, 0.0);
  plate += vec3(0.20, 0.23, 0.32) * band * (0.18 + 0.82 * top) * 0.55;
  plate += vec3(0.05, 0.06, 0.09) * (1.0 - smoothstep(0.0, 0.5, -dc)) * step(dc, 0.0) * top * 0.5;
  plate += S * 0.50 + W * 0.28;
  plate += (hash(fc) - 0.5) / 255.0;

  // outside: the plate's shadow (down and back), and the key light as haze on the page
  float ds = sdBox(u - ctr - vec2(0.0, 0.7), hb + 0.1, 0.8);
  float sh = (1.0 - smoothstep(-0.3, 1.6, ds)) * 0.55 * (1.0 - inside);
  vec3 haze = W * 0.75 + S * 0.35;
  haze *= (1.0 - inside) * (1.0 - sh);
  vec4 outside = vec4(haze, sh + (1.0 - sh) * maxc(haze));
  o = mix(outside, vec4(plate, 1.0), inside);
}`;

// Contact shadow under every cap, drawn for all caps before any cap so a neighbour never covers a cap.
const SHADOW_VS = HEAD + XF + `
in vec2 a_c; in vec4 a_rect; in vec4 a_dyn;
out vec2 v_p; out vec2 v_half;
void main() {
  vec2 hs = a_rect.zw * 0.5;
  vec2 q = (a_c * 2.0 - 1.0) * (hs + 0.34);
  v_p = q; v_half = hs;
  gl_Position = vec4(toClip(a_rect.xy + hs + q), 0.0, 1.0);
}`;

const SHADOW_FS = HEAD + SDF + `
in vec2 v_p; in vec2 v_half;
out vec4 o;
void main() {
  float d = sdBox(v_p - vec2(0.0, 0.05), v_half - 0.04, 0.12);
  float a = (1.0 - smoothstep(-0.04, 0.16, d)) * 0.62;
  o = vec4(0.0, 0.0, 0.0, a);
}`;

const KEY_VS = HEAD + XF + `
in vec2 a_c; in vec4 a_rect; in vec4 a_uv; in vec4 a_dyn; in vec2 a_join;
out vec2 v_p; out vec2 v_half; out vec3 v_col; out float v_press; out vec4 v_cell; out vec2 v_join;
void main() {
  vec2 hs = a_rect.zw * 0.5;
  vec2 q = (a_c * 2.0 - 1.0) * (hs + 0.03);
  v_p = q; v_half = hs; v_col = a_dyn.rgb; v_press = a_dyn.w; v_cell = a_uv; v_join = a_join;
  gl_Position = vec4(toClip(a_rect.xy + hs + q), 0.0, 1.0);
}`;

const KEY_FS = HEAD + SDF + `
uniform vec4 u_xf; uniform sampler2D u_atlas; uniform float u_legend;
in vec2 v_p; in vec2 v_half; in vec3 v_col; in float v_press; in vec4 v_cell; in vec2 v_join;
out vec4 o;
float legendAt(vec2 cuv) {
  return texture(u_atlas, v_cell.xy + clamp(cuv, 0.0, 1.0) * v_cell.zw).a;
}
void main() {
  float aa = 0.9 / u_xf.x;
  // the cap: a footprint on the plate, a smaller dished top lifted above it. A slot of the space bar that
  // touches its neighbour (v_join: left, right) has no gap and square corners on that side: its rect is wider
  // by the gap there, so the cap reaches the shared edge.
  float jside = v_p.x < 0.0 ? v_join.x : v_join.y;
  vec2 foot = v_half - 0.035;
  float df = sdBox(v_p, foot, mix(0.13, 0.0, jside));
  float cov = 1.0 - smoothstep(-aa, aa, df);
  if (cov <= 0.0) discard;

  float lum = dot(v_col, vec3(0.3, 0.59, 0.11));
  float lit = smoothstep(0.0, 0.07, lum);
  vec3 col = v_col * (1.0 + 0.45 * v_press);
  float low = smoothstep(-0.6, 0.9, v_p.y / v_half.y);

  // the top stops 0.115 short of the footprint's sides, but not on a joined side
  vec2 tc = vec2(0.0, -0.05 + v_press * 0.04);
  vec2 inset = vec2(mix(0.115, 0.0, v_join.x), mix(0.115, 0.0, v_join.y));
  vec2 th = foot - vec2((inset.x + inset.y) * 0.5, 0.1);
  vec2 fp = v_p - tc - vec2((inset.x - inset.y) * 0.5, 0.0);
  float tside = fp.x < 0.0 ? v_join.x : v_join.y;
  float dt = sdBox(fp, th, mix(0.1, 0.0, tside));
  float top = 1.0 - smoothstep(-aa, aa, dt);
  vec2 tp = fp / th;
  tp.x *= 1.0 - tside; // one dish across the bar, not one per slot
  float ty = clamp(tp.y, -1.0, 1.0);

  // walls: dark, a touch lighter under the lip of the top, key light leaking out of the gap at the base
  vec3 wall = mix(vec3(0.060, 0.068, 0.088), vec3(0.020, 0.023, 0.032), smoothstep(-0.2, 0.7, v_p.y / v_half.y));
  // no light leaking from the seam between joined slots: there the distance to the edge is the vertical one
  float base = 1.0 - smoothstep(0.0, 0.085, jside > 0.5 ? foot.y - abs(v_p.y) : -df);
  wall += col * base * (0.30 + 0.75 * low) * 1.15;
  wall += col * 0.05 * low;

  // top: a dish, light from above, a bevel highlight on the upper edge, a narrow glow on the lower edge
  vec3 capOff = vec3(0.118, 0.130, 0.160);
  float dish = 1.0 - 0.16 * (1.0 - smoothstep(0.0, 1.1, length(tp * vec2(0.8, 1.0))));
  vec3 face = capOff * dish * (1.16 - 0.30 * (ty * 0.5 + 0.5));
  face += col * (0.045 + 0.05 * low) * (0.6 + 0.4 * lit);
  float inner = (1.0 - smoothstep(0.0, 0.075, tside > 0.5 ? th.y - abs(fp.y) : -dt)) * step(dt, 0.0);
  face += vec3(0.115, 0.125, 0.155) * inner * smoothstep(0.35, -0.9, ty) * 0.9;
  face += col * inner * (0.22 + 0.55 * low);

  // legend: dim when unlit, the key colour (full strength, never white) when lit
  vec2 cuv = (v_p - tc) / (v_half * 2.0) + 0.5;
  float la = legendAt(cuv) * top * u_legend;
  vec2 ho = vec2(0.03) / (v_half * 2.0);
  float halo = 0.25 * (legendAt(cuv + vec2(ho.x, 0.0)) + legendAt(cuv - vec2(ho.x, 0.0)) + legendAt(cuv + vec2(0.0, ho.y)) + legendAt(cuv - vec2(0.0, ho.y)));
  halo *= top * u_legend;
  float L = clamp(lum * 2.4, 0.0, 1.0);
  vec3 ink = col / max(maxc(col), 0.002);
  vec3 litInk = ink * (0.62 + 0.38 * L);
  vec3 dimInk = vec3(0.40, 0.43, 0.50) * 0.80;
  face += col * halo * 0.30 * L;
  face = mix(face, mix(dimInk, litInk, lit), la * 0.94);
  face *= 1.0 - v_press * 0.20;

  vec3 c = mix(wall, face, top);
  c = c / (1.0 + 0.42 * maxc(c));
  o = vec4(c * cov, cov);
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
    g.font = `600 ${long ? 18 : 25}px Geist, system-ui, sans-serif`;
    g.fillText(label, c.x + c.w / 2, c.y + c.h / 2 + 1, c.w - 16);
  });
  return { canvas: cv, cells, AW, AH };
}

// opts: pad, margin (px), lift, gain, legends, `quality: 'card'` (a quarter of the light-map work, for many small
// boards), `preserve` (keep the drawing buffer: a canvas that is read by drawImage), onLost / onRestored.
export function createGLBoard(canvas, layout, opts = {}) {
  const o = { pad: 0.55, margin: 8, gain: 1, lift: 0, legends: true, quality: 'full', preserve: false, ...opts };
  const gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power', preserveDrawingBuffer: o.preserve });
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
  let shadowVao;
  let keyVao;
  let atlasTex;
  let dyn = new Float32Array(0);
  let n = 0;
  let cw = 0;
  let ch = 0;
  let dpr = 1;
  let fixed = null;
  let tex = [];
  let fbo = [];
  let lw = 1;
  let lh = 1;
  const card = o.quality === 'card';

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
      plate: program(gl, QUAD_VS, PLATE_FS),
      shadow: program(gl, SHADOW_VS, SHADOW_FS),
      key: program(gl, KEY_VS, KEY_FS),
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
    shadowVao = null;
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
      // A joined side grows by the cap's gap (0.035), so the caps of the space bar meet with none.
      const [jl, jr] = joins[i];
      rects.set([k.rect[0] - (jl ? 0.035 : 0), k.rect[1], k.rect[2] + (jl ? 0.035 : 0) + (jr ? 0.035 : 0), k.rect[3]], i * 4);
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

    for (const v of [lightVao, shadowVao, keyVao]) if (v) gl.deleteVertexArray(v);
    lightVao = gl.createVertexArray();
    gl.bindVertexArray(lightVao);
    attr(progs.light, 'a_c', corner, 2, 0);
    attr(progs.light, 'a_rect', rectBuf, 4, 1);
    attr(progs.light, 'a_dyn', dynBuf, 4, 1);
    shadowVao = gl.createVertexArray();
    gl.bindVertexArray(shadowVao);
    attr(progs.shadow, 'a_c', corner, 2, 0);
    attr(progs.shadow, 'a_rect', rectBuf, 4, 1);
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

  function sizeTargets() {
    canvas.width = cw;
    canvas.height = ch;
    const div = card ? 8 : 4;
    lw = Math.max(8, Math.ceil(cw / div));
    lh = Math.max(8, Math.ceil(ch / div));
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

  function resize() {
    if (fixed) return;
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = canvas.clientWidth || canvas.width;
    const h = canvas.clientHeight || canvas.height;
    const scale = Math.min(1, Math.sqrt(2.4e6 / Math.max(1, w * h * dpr * dpr)));
    cw = Math.max(1, Math.round(w * dpr * scale));
    ch = Math.max(1, Math.round(h * dpr * scale));
    sizeTargets();
  }

  // A board in an off-screen canvas: the pixel size is given, not read from the layout of the page.
  function setSize(w, h) {
    fixed = { w, h };
    dpr = 1;
    cw = Math.max(1, Math.round(w));
    ch = Math.max(1, Math.round(h));
    sizeTargets();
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
    const f = fitBoard(layout, cw, ch, o.margin * (fixed ? 1 : dpr), o.pad, o.lift);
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

    // 2. small blur into 2, wide blur into 3 (0 -> 1 -> 2 is the small one, then 2 -> 1 -> 3 the wide one)
    gl.bindVertexArray(emptyVao);
    if (card) {
      blur(0, 1, 1.4, 0);
      blur(1, 2, 0, 1.4);
      blur(2, 1, 3.4, 0);
      blur(1, 3, 0, 3.4);
    } else {
      blur(0, 1, 1.2, 0);
      blur(1, 2, 0, 1.2);
      blur(2, 1, 3.2, 0);
      blur(1, 3, 0, 3.2);
      blur(3, 1, 6.5, 0);
      blur(1, 3, 0, 6.5);
    }

    // 3. the plate, its shadow and the haze, over a clear canvas
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, cw, ch);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.useProgram(progs.plate.p);
    bindTex(0, tex[2]);
    bindTex(1, tex[3]);
    gl.uniform1i(progs.plate.u.u_s, 0);
    gl.uniform1i(progs.plate.u.u_w, 1);
    gl.uniform4f(progs.plate.u.u_xf, f.s, f.ox, f.oy, 0);
    gl.uniform2f(progs.plate.u.u_res, cw, ch);
    gl.uniform2f(progs.plate.u.u_size, layout.size[0], layout.size[1]);
    gl.uniform1f(progs.plate.u.u_pad, o.pad);
    gl.uniform1f(progs.plate.u.u_gain, o.gain);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // 4. cap shadows, then the caps (premultiplied alpha)
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(progs.shadow.p);
    gl.uniform4f(progs.shadow.u.u_xf, f.s, f.ox, f.oy, 0);
    gl.uniform2f(progs.shadow.u.u_res, cw, ch);
    gl.bindVertexArray(shadowVao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, n);
    gl.useProgram(progs.key.p);
    bindTex(2, atlasTex);
    gl.uniform1i(progs.key.u.u_atlas, 2);
    gl.uniform1f(progs.key.u.u_legend, o.legends && f.s > 15 ? 1 : 0);
    gl.uniform4f(progs.key.u.u_xf, f.s, f.ox, f.oy, 0);
    gl.uniform2f(progs.key.u.u_res, cw, ch);
    gl.bindVertexArray(keyVao);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, n);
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
      if (fixed) sizeTargets();
    } catch {
      return; // still unusable: the owner's `onLost` timer gives up
    }
    lost = false;
    if (o.onRestored) o.onRestored();
  });
  return { kind: 'gl', resize, setSize, draw, setLayout, destroy, get lost() { return lost; } };
}
