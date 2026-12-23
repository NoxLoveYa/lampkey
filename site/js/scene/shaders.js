// The GLSL of the keyboard (board-gl.js): the light keyboard of the app (crates/gui/src/draw/material.rs, LIGHT) as a solid:
// warm porcelain caps on a plate in a white case, in a room with two warm lamps (cream from the upper left, peach from the
// right).
// The key light is drawn first into a small light map in the board's own plane (rgb: the light in the gaps, alpha: how
// much the caps shade the plate); every solid reads it back.

const HEAD = '#version 300 es\nprecision highp float;\n';

const COMMON = `
uniform mat4 u_vp; uniform vec2 u_size; uniform float u_margin;
// a place on the board (middle at 0,0) in the light map
vec2 mapUv(vec2 xz) { return (xz + u_size * 0.5 + u_margin) / (u_size + 2.0 * u_margin); }
`;

const LIGHTS = `
uniform vec3 u_eye; uniform vec2 u_mouse; uniform sampler2D u_map; uniform float u_glow;
const vec3 CREAM = vec3(1.0, 0.930, 0.820);
const vec3 PEACH = vec3(1.0, 0.640, 0.420);
vec3 creamDir() { return normalize(vec3(-0.55 + u_mouse.x * 0.30, 0.66, -0.50 + u_mouse.y * 0.18)); }
vec3 peachDir() { return normalize(vec3(0.90 + u_mouse.x * 0.12, 0.42, 0.05)); }
// the light that falls on a matte face; the cream lamp stands at the left end of the board, the peach one at the right
vec3 falls(vec3 n, vec3 p) {
  float x = clamp(p.x / u_size.x + 0.5 + u_mouse.x * 0.10, 0.0, 1.0);
  vec3 l = mix(vec3(0.150, 0.125, 0.105), vec3(0.560, 0.545, 0.520), 0.5 + 0.5 * n.y);
  l += CREAM * 0.86 * mix(1.12, 0.66, x) * max(dot(n, creamDir()), 0.0);
  l += PEACH * 0.62 * mix(0.10, 1.0, x * x) * max(dot(n, peachDir()), 0.0);
  l += vec3(0.330, 0.290, 0.250) * 0.60 * max(n.z, 0.0); // from the viewer's side
  return l;
}
// what the porcelain mirrors in direction d: a dim room and the two lamps
vec3 room(vec3 d) {
  vec3 col = mix(vec3(0.060, 0.045, 0.035), vec3(0.300, 0.270, 0.235), smoothstep(-0.25, 0.95, d.y));
  col += CREAM * 0.95 * smoothstep(0.70, 0.99, dot(d, creamDir()));
  col += PEACH * 0.80 * smoothstep(0.76, 0.99, dot(d, peachDir()));
  return col;
}
float top3(vec3 c) { return max(c.r, max(c.g, c.b)); }
// a pale surface in the light of a key takes its hue and stays as bright
vec3 bathed(vec3 c, vec3 light, float k) {
  float m = top3(light);
  return mix(c, light / max(m, 0.001) * top3(c), min(m * k * u_glow, 0.9));
}
float box(vec2 p, vec2 b, float r) { vec2 d = abs(p) - b + r; return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r; }
vec3 encode(vec3 c) { return pow(c / (1.0 + 0.30 * max(c.r, max(c.g, c.b))), vec3(1.0 / 2.2)); }
float grain(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
`;

const SOLID_IN = `
in vec4 a_corner; in vec4 a_ring; in vec3 a_normal;
vec3 solid(vec2 center, vec2 half_, out vec3 n) {
  vec2 b = max(half_ - a_ring.y - a_ring.z, 0.0);
  vec2 xz = (a_corner.xy * b + a_corner.zw * a_ring.z) * a_ring.w;
  n = normalize(vec3(a_corner.z * a_normal.x, a_normal.y, a_corner.w * a_normal.x));
  return vec3(center.x + xz.x, a_ring.x, center.y + xz.y);
}
`;

// ---- the light map: per key a soft patch of its colour, and its shade --------------------------------------------------
export const LIGHT_VS = HEAD + COMMON + `
in vec2 a_c; in vec4 a_key; in vec4 a_dyn;
out vec2 v_p; out vec2 v_h; out vec4 v_col;
void main() {
  vec2 h = a_key.zw * 0.5;
  vec2 q = (a_c * 2.0 - 1.0) * (h + 0.7);
  v_p = q; v_h = h; v_col = vec4(a_dyn.rgb * (1.0 + 0.7 * a_dyn.w), 1.0 + 0.25 * a_dyn.w);
  gl_Position = vec4(mapUv(a_key.xy + q) * 2.0 - 1.0, 0.0, 1.0);
}`;
export const LIGHT_FS = HEAD + `
in vec2 v_p; in vec2 v_h; in vec4 v_col; out vec4 o;
void main() {
  float d = length(max(abs(v_p) - v_h + 0.20, 0.0));
  float s = length(max(abs(v_p - vec2(0.03, 0.06)) - v_h + 0.16, 0.0)); // the shadow leans away from the cream lamp
  o = vec4(v_col.rgb * exp(-d * d * 10.0) * 0.62, v_col.a * exp(-s * s * 26.0));
}`;

// ---- caps ----------------------------------------------------------------------------------------------------------------
export const CAP_VS = HEAD + COMMON + SOLID_IN + `
in vec4 a_key; in vec4 a_uv; in vec4 a_dyn; in float a_tone;
out vec3 v_pos; out vec3 v_n; out vec2 v_p; out vec2 v_h; out vec3 v_col; out float v_press; out vec2 v_cell; out float v_part; out float v_tone; out float v_up; flat out vec2 v_mid;
void main() {
  v_mid = a_key.xy;
  vec2 h = a_key.zw * 0.5 - 0.035;
  vec3 p = solid(a_key.xy, h, v_n);
  v_p = p.xz - a_key.xy; v_h = h;
  v_press = a_dyn.w; v_col = a_dyn.rgb; v_part = a_normal.z; v_tone = a_tone;
  v_up = p.y / 0.21;
  p.y -= a_dyn.w * 0.11;
  v_pos = p;
  v_cell = a_uv.xy + (v_p / (a_key.zw) + 0.5) * a_uv.zw;
  gl_Position = u_vp * vec4(p, 1.0);
}`;
export const CAP_FS = HEAD + COMMON + LIGHTS + `
uniform sampler2D u_atlas; uniform vec4 u_bar[5]; uniform int u_bars;
in vec3 v_pos; in vec3 v_n; in vec2 v_p; in vec2 v_h; in vec3 v_col; in float v_press; in vec2 v_cell; in float v_part; in float v_tone; in float v_up; flat in vec2 v_mid;
out vec4 o;
const vec3 UNLIT = vec3(0.941, 0.929, 0.906);          // #f0ede7, as the screen shows it
const vec3 UNLIT_MODIFIER = vec3(0.902, 0.878, 0.839); // the keys around the letters, a shade deeper
// The light in the cap at this point: the key's own, or under a split space bar (tone -1) a blend from light to light.
vec3 keyLight() {
  if (v_tone > -0.5) return v_col;
  vec3 c = u_bar[0].rgb;
  for (int i = 1; i < u_bars; i++) c = mix(c, u_bar[i].rgb, smoothstep(u_bar[i - 1].w, u_bar[i].w, v_mid.x + v_p.x));
  return c;
}
// The colour of a cap: the key's own, lifted where it is dim. A dim blue or red stays deep; a dim orange or white, which
// would be brown or grey, fades into the porcelain.
vec3 capColour(vec3 key) {
  vec3 led = pow(key, vec3(1.0 / 2.2));
  float m = top3(led);
  float pale = smoothstep(0.20, 0.42, dot(key / max(top3(key), 1e-4), vec3(0.2126, 0.7152, 0.0722)));
  vec3 own = led / max(m, 0.004) * pow(m, mix(0.6, 0.35, pale));
  return pow(mix(mix(UNLIT, UNLIT_MODIFIER, max(v_tone, 0.0)), own, mix(smoothstep(0.0, 0.25, m), pow(m, 0.65), pale)), vec3(2.2));
}
void main() {
  vec3 n = normalize(v_n);
  float top = step(0.5, v_part);
  // the top is a shallow dish
  vec2 at = v_p / v_h;
  if (top > 0.5) n = normalize(vec3(-0.07 * at.x, 1.0, -0.06 * at.y));
  vec3 v = normalize(u_eye - v_pos);
  float up = clamp(v_up, 0.0, 1.0);
  vec3 key = keyLight();
  vec3 cap = capColour(key);
  float lit = pow(top3(key), 1.0 / 2.2) * u_glow;
  float rim = top > 0.5 ? smoothstep(0.30, 1.0, pow(dot(at * at * at * at, vec2(1.0)), 0.25)) : 1.0;

  // soft light, darker toward the foot where the neighbours stand; a lit cap is a lamp shade: it has its own even light,
  // so the lamps of the room do not turn its colour
  vec3 light = falls(n, v_pos) * mix(0.44, 1.0, smoothstep(0.0, 0.92, up)) * (1.0 - 0.10 * v_press);
  light = mix(light, vec3(mix(dot(light, vec3(0.333)), 1.0, 0.42) + 0.10 * rim + 0.35 * v_press), 0.86 * lit);
  vec3 c = cap * light;
  c += room(reflect(-v, n)) * (0.014 + 0.16 * pow(1.0 - max(dot(n, v), 0.0), 5.0)) * up;
  // and the light of the gap on the walls
  c = bathed(c, texture(u_map, mapUv(v_pos.xz)).rgb, 0.9 * pow(1.0 - up, 1.2));

  if (top > 0.5) {
    float ink = min(1.0, texture(u_atlas, v_cell).a * 1.12);
    // Black or white, whichever stands out more from the cap. Judged once per cap, never a mix of the two: half way between
    // them is the colour of the cap itself. Black print takes the soft edge of the glyph too: light spreads, print does not.
    float face = dot(cap, vec3(0.2126, 0.7152, 0.0722));
    c = face < 0.179 ? mix(c, vec3(4.0), ink) : mix(c, vec3(0.004), smoothstep(0.04, 0.50, ink));
  }
  o = vec4(encode(c), 1.0);
}`;

// ---- the body ------------------------------------------------------------------------------------------------------------
export const CASE_VS = HEAD + COMMON + SOLID_IN + `
uniform vec2 u_half;
out vec3 v_pos; out vec3 v_n; out float v_part;
void main() {
  vec3 p = solid(vec2(0.0), u_half, v_n);
  v_pos = p; v_part = a_normal.z;
  gl_Position = u_vp * vec4(p, 1.0);
}`;
export const CASE_FS = HEAD + COMMON + LIGHTS + `
in vec3 v_pos; in vec3 v_n; in float v_part; out vec4 o;
const vec3 CASE_BACK  = vec3(1.0, 1.0, 1.0);       // #ffffff
const vec3 CASE_FRONT = vec3(0.812, 0.781, 0.736); // #e8e4de
const vec3 LIP        = vec3(0.573, 0.534, 0.477); // #c6c0b6
const vec3 EDGE       = vec3(1.0, 1.0, 1.0);       // #ffffff
const vec3 PLATE      = vec3(0.280, 0.255, 0.225); // #8f8981
void main() {
  vec3 n = normalize(v_n);
  vec3 v = normalize(u_eye - v_pos);
  vec3 r = reflect(-v, n);
  vec4 map = texture(u_map, mapUv(v_pos.xz));
  vec3 light = falls(n, v_pos);
  vec3 c;
  if (v_part > 1.5) {
    c = EDGE * light * 1.10 + room(r) * 0.25;
  } else if (v_part < 0.5) {
    c = bathed(LIP * light, map.rgb, 0.4);
  } else {
    float along = v_pos.z / u_size.y + 0.5;
    c = mix(CASE_BACK, CASE_FRONT, clamp(along, 0.0, 1.0)) * light;
    c = bathed(c, map.rgb, 0.8);
    // the plate the keys stand on lies a little lower: the case throws its shadow on it from the cream lamp's side
    vec2 well = u_size * 0.5 + 0.07;
    float d = box(v_pos.xz, well, 0.24);
    float aa = max(fwidth(d), 0.004);
    vec3 plate = PLATE * light * (1.0 - 0.52 * min(map.a, 1.0));
    plate *= mix(0.62, 1.0, smoothstep(-0.02, 0.16, -box(v_pos.xz - vec2(0.05, 0.08), well, 0.24)));
    plate = bathed(plate * (1.0 + 0.9 * top3(map.rgb) * u_glow), map.rgb, 1.7);
    c = mix(plate, c, smoothstep(-aa, aa, d));
  }
  c *= 0.99 + 0.02 * grain(floor(v_pos.xz * 60.0));
  o = vec4(encode(c), 1.0);
}`;

// ---- under the board: its shadow and a little of its light on the ground ------------------------------------------------
export const FLOOR_VS = HEAD + COMMON + `
in vec2 a_c; uniform float u_floor; uniform float u_reach;
out vec2 v_xz;
void main() {
  v_xz = (a_c * 2.0 - 1.0) * (u_size * 0.5 + u_reach);
  gl_Position = u_vp * vec4(v_xz.x, u_floor, v_xz.y, 1.0);
}`;
export const FLOOR_FS = HEAD + COMMON + `
uniform sampler2D u_map; uniform float u_glow; uniform float u_reach; uniform float u_shadow; uniform vec2 u_px;
in vec2 v_xz; out vec4 o;
const vec3 SHADOW = vec3(0.034, 0.027, 0.019); // the brown of the app's shadow, #463a28, as deep as the dark cloth needs it
float box(vec2 p, vec2 b, float r) { vec2 d = abs(p) - b + r; return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r; }
void main() {
  // a tight shadow where it stands and a wide one from the lamp behind it
  float near = box(v_xz - vec2(0.02, 0.10), u_size * 0.5 + 0.22, 0.6);
  float wide = box(v_xz - vec2(0.25, 0.75), u_size * 0.5 + 0.10, 1.0);
  float shade = u_shadow * (0.62 * exp(-max(near, 0.0) * 3.6) + 0.52 * exp(-max(wide + 0.3, 0.0) * 0.85));
  // the nearest lit keys, blurred more the further the light has travelled
  vec2 on = clamp(v_xz, -u_size * 0.5, u_size * 0.5);
  float away = length(v_xz - on);
  vec2 from = mix(v_xz, on, 0.9);
  vec3 light = vec3(0.0);
  // a wide blur by hand: one texel of the small mip would show as a square
  for (int i = 0; i < 12; i++) {
    float turn = float(i) * 2.39996;
    vec2 at = from + vec2(cos(turn), sin(turn)) * sqrt((float(i) + 0.5) / 12.0) * (1.1 + 0.7 * away);
    light += textureLod(u_map, mapUv(clamp(at, -u_size * 0.5, u_size * 0.5)), 3.0).rgb;
  }
  light *= exp(-away * 1.15) * u_glow * 0.030;
  vec2 q = abs(v_xz) / (u_size * 0.5 + u_reach);
  // nothing reaches the end of the quad or the border of the canvas, where it would show as a straight cut
  vec2 b = min(gl_FragCoord.xy, u_px - gl_FragCoord.xy) / (u_px.y * 0.16);
  float edge = (1.0 - smoothstep(0.66, 1.0, max(q.x, q.y))) * smoothstep(0.0, 1.0, min(b.x, 1.0)) * smoothstep(0.0, 1.0, min(b.y, 1.0));
  light = pow(light / (1.0 + light), vec3(1.0 / 2.2)) * 0.62 * edge;
  shade *= edge;
  o = vec4(light * (1.0 - shade * 0.5) + SHADOW * shade, shade);
}`;

// ---- a sheet of light: one layer of a profile, floating over the board ----------------------------------------------
export const SHEET_VS = HEAD + COMMON + `
in vec2 a_c; in vec4 a_key; in vec4 a_dyn; uniform float u_y; uniform float u_slab; uniform float u_pad;
out vec2 v_p; out vec2 v_h; out vec3 v_col; out vec2 v_xz;
void main() {
  // the slab under the tiles is the same quad, as large as the board
  vec2 center = mix(a_key.xy, vec2(0.0), u_slab);
  vec2 h = mix(a_key.zw * 0.5 - 0.05, u_size * 0.5 + u_pad, u_slab);
  vec2 q = (a_c * 2.0 - 1.0) * (h + 0.12);
  v_p = q; v_h = h; v_col = a_dyn.rgb; v_xz = center + q;
  gl_Position = u_vp * vec4(v_xz.x, u_y, v_xz.y, 1.0);
}`;
export const SHEET_FS = HEAD + COMMON + `
uniform float u_slab; uniform float u_alpha; uniform float u_hi; uniform sampler2D u_atlas;
in vec2 v_p; in vec2 v_h; in vec3 v_col; in vec2 v_xz; out vec4 o;
float box(vec2 p, vec2 b, float r) { vec2 d = abs(p) - b + r; return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r; }
void main() {
  float r = mix(0.16, 0.5, u_slab);
  float d = box(v_p, v_h, r);
  float aa = max(fwidth(d), 1e-4);
  float in_ = 1.0 - smoothstep(-aa, aa, d);
  float w = mix(0.030, 0.040, u_slab);
  float line = in_ * smoothstep(-w - aa * 1.5, -w, d);
  if (u_slab > 0.5) {
    float sweep = 0.5 + 0.5 * v_xz.x / (u_size.x * 0.5);
    vec3 rim = mix(vec3(1.0, 0.94, 0.85), vec3(1.0, 0.76, 0.58), smoothstep(0.35, 1.0, sweep));
    vec3 c = rim * line * (0.45 + 0.55 * u_hi);
    float a = in_ * (0.16 + 0.05 * u_hi);
    vec3 fill = vec3(0.34, 0.27, 0.22) * a;
    o = vec4(fill + c, max(a, line * 0.6)) * u_alpha;
    return;
  }
  float mx = max(v_col.r, max(v_col.g, v_col.b));
  float lit = smoothstep(0.0, 0.08, mx) * pow(mx, 0.45); // a dim colour is a thin one, not a dark one
  vec3 col = pow(v_col / max(mx, 0.004) / 1.2, vec3(1.0 / 2.2));
  float glass = in_ * (0.56 + 0.18 * (-v_p.y / v_h.y));
  vec3 c = col * (glass + line * 0.55) * lit + vec3(0.80, 0.70, 0.60) * line * 0.22 * (1.0 - lit);
  o = vec4(c, max(in_ * 0.72 * lit, line * 0.2)) * u_alpha;
}`;
