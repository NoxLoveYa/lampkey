// The GLSL of the page ground (fluid.js runs it): folded silk made of light.
// Two stacks of overlapping sheets, bent by a cheap domain warp (sines, no noise texture). A sheet is brightest at its
// edge, fades across its width and lies in the shadow of the next one, so there is always a hard lit rim, a deep body
// and a dark gap. The palette is fixed: the app's charcoal with cream, peach, terracotta, honey, dusty rose and a little plum,
// the cloth of a warm room in the evening. The playing keyboard only tints what is near it.

export const MAX_RIPPLES = 8;
export const MAX_CALM = 10; // the blocks of two pages while one gives way to the other

export const VS = `#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

export const FS = `#version 300 es
precision highp float;
uniform vec2 u_res;
uniform float u_t;       // seconds
uniform float u_scroll;  // screens scrolled
uniform vec2 u_mouse;    // -1..1, eased
uniform float u_cap;     // the brightest luminance the ground may have anywhere on this page
uniform vec3 u_tint[3];  // the board's colours, linear
uniform float u_energy;  // how much of the board is lit
uniform vec4 u_focus;    // the board: centre (uv), half size (uv)
uniform float u_near;    // how much of the board is on screen
uniform vec4 u_ripple[${MAX_RIPPLES}];     // centre (p units), age in seconds (negative: none), strength
uniform vec3 u_rippleCol[${MAX_RIPPLES}];  // linear
uniform float u_travel;  // how far the changes of page have moved the cloth, screens' heights to the left
uniform vec3 u_sweep;    // a change of page: where its crest stands (s units), the way it runs (-1, 1), strength (0: none)
uniform vec4 u_calm[${MAX_CALM}];          // text blocks: centre (uv), half size (uv)
uniform float u_calmCap[${MAX_CALM}];      // the brightest luminance allowed behind each; 0: unused
out vec4 o;

const vec3 PAGE       = vec3(0.0050, 0.0046, 0.0037); // #171614, the app's page
const vec3 PLUM       = vec3(0.1450, 0.0189, 0.0478); // #6a2a40; the first two of three sheets: plum or terracotta where dim,
const vec3 TERRACOTTA = vec3(0.4878, 0.0869, 0.0478); // #b85440
const vec3 PEACH      = vec3(1.0000, 0.3489, 0.1768); // #ff9e74; peach where lit,
const vec3 CREAM      = vec3(1.0000, 0.7969, 0.5860); // #ffe6c8; cream at the edge
const vec3 WINE       = vec3(0.1011, 0.0104, 0.0356); // #5a2038; the third sheet: wine where dim,
const vec3 ROSE       = vec3(0.6121, 0.1450, 0.1768); // #cc6a74; dusty rose where lit,
const vec3 HONEY      = vec3(1.0000, 0.5860, 0.3112); // #ffc896; honey at the edge

float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float hash1(float n) { return fract(sin(n * 12.9898) * 43758.5453); }

// A place on the cloth: x counts the sheets (its whole part names one), y runs along their edges.
vec2 drape(vec2 p, float t, float lie, float density) {
  vec2 q = mat2(cos(lie), sin(lie), -sin(lie), cos(lie)) * p;
  q.x += 0.34 * sin(q.y * 1.25 + t * 0.13) + 0.13 * sin(q.y * 2.7 - t * 0.17 + 1.7);
  q.y += 0.22 * sin(q.x * 1.6 - t * 0.11);
  q.x += 0.045 * sin(q.y * 5.3 + t * 0.21 + 4.1);
  // the stack fans out: the sheets run together at some places and spread at others
  float a = q.x * density * (1.0 + 0.30 * sin(q.y * 0.9 + 0.6));
  a += 0.36 * sin(a * 1.31 + 0.8) + 0.10 * sin(a * 2.9 + q.y * 0.9); // and no two are as wide
  return vec2(a, q.y);
}

// The light of one sheet, f (0 at its lit edge, 1 where the next sheet covers it) and y along it.
// rgb: light; a: how much of what lies below still shows.
vec4 sheet(float id, float f, float y, float t, float warm) {
  float r = hash1(id + 3.7);
  float r2 = hash1(id * 1.7 + 9.2);
  // each sheet is lit over a stretch of its length, and the stretch drifts; where one is dark its neighbours are not
  float w = 0.5 + 0.5 * sin(y * 2.10 + t * 0.13 + id * 2.3 + r2 * 1.4);
  float third = 1.0 - step(0.5, mod(id + warm, 3.0));
  float lit = mix(mix(0.10, 0.42, third), 1.0, smoothstep(0.08, 0.85, w));
  // every third sheet has the second set of colours, and only where it is lit (warm: 0, 1 or 2, which third)
  float hue = third * smoothstep(0.30, 0.56, lit);
  float reach = mix(5.2, 1.7, lit) * mix(0.8, 1.3, r2);
  float fall = exp(-f * reach);
  // fibres: streaks that run with the sheet, broad ones and fine ones
  float fx = f * (0.7 + 0.6 * r2);
  float fib = 0.55 * sin(fx * 31.0 + 2.2 * sin(y * 1.1 + id) + 9.0 * r) + 0.45 * sin(fx * 83.0 + 1.6 * sin(y * 1.9 - id));
  fib = 1.0 + 0.20 * fib * smoothstep(0.015, 0.2, f);
  float hot = exp(-f * 24.0) * lit * lit;
  float rim = exp(-f * 95.0) * (0.12 + 1.10 * lit);
  // a sheen across the middle, where the sheet bulges toward the light
  float sheen = exp(-pow((f - 0.34 - 0.10 * sin(y * 1.7 + id)) * 5.0, 2.0)) * lit;
  vec3 firstC = mix(mix(PLUM, TERRACOTTA, smoothstep(0.10, 0.60, r2)), PEACH, fall * fall * lit);
  vec3 thirdC = mix(WINE, ROSE, fall * (0.35 + 0.65 * lit));
  vec3 c = mix(firstC, thirdC, hue) * (fall * (0.09 + 0.91 * lit) + sheen * 0.16) * fib;
  // the crest: cream where the light is strongest; where there is less, the colour of the cloth under it, never a dull beige
  float crest = hot * 0.62 + rim * 1.1;
  c += mix(mix(PEACH, ROSE, hue), mix(CREAM, HONEY, hue), smoothstep(0.30, 1.05, crest)) * crest;
  // the next sheet's shadow falls on the far side of this one
  c *= 1.0 - 0.92 * smoothstep(0.5, 1.0, f);
  return vec4(c, 1.0 - fall);
}

vec4 sheets(vec2 p, float t, float lie, float density, float warm) {
  vec2 q = drape(p, t, lie, density);
  float id = floor(q.x);
  float f = q.x - id;
  float aa = clamp(fwidth(q.x) * 2.4, 0.0005, 0.2);
  vec4 cur = sheet(id, f, q.y, t, warm);
  vec4 below = sheet(id - 1.0, 1.0, q.y, t, warm);
  return mix(below, cur, smoothstep(0.0, aa, f));
}

vec3 deeper(vec3 c) { return c * c / max(max(c.r, max(c.g, c.b)), 1e-4); }

void main() {
  vec2 uv = gl_FragCoord.xy / u_res;
  float asp = u_res.x / u_res.y;
  vec2 s = (uv - 0.5) * vec2(asp, 1.0);
  // a narrow screen sees the cloth from further away, so it still holds more than one fold
  vec2 p = s * (asp < 1.0 ? 1.3 : 1.0);

  // rings from pressed keys push the cloth outward and carry the key's colour
  vec3 ring = vec3(0.0);
  vec2 push = vec2(0.0);
  for (int i = 0; i < ${MAX_RIPPLES}; i++) {
    float age = u_ripple[i].z;
    if (age < 0.0) continue;
    vec2 d = s - u_ripple[i].xy;
    d.y *= 1.5; // the ring lies on the ground, seen at an angle
    float r = length(d) + 1e-4;
    float front = age * 0.95;
    float w = 0.030 + age * 0.055;
    float x = (r - front) / w;
    float env = exp(-x * x) * exp(-age * 1.55) * u_ripple[i].w;
    push += d / r * env * 0.11;
    ring += u_rippleCol[i] * env;
    ring += u_rippleCol[i] * exp(-r * r * 26.0) * exp(-age * 5.0) * 0.7 * u_ripple[i].w;
  }
  p -= push;

  // a change of page: a crest runs across, lifts the cloth and draws it along
  float behind = (u_sweep.x - (s.x + 0.32 * s.y)) * u_sweep.y; // how far it has passed this place
  float crest = u_sweep.z * exp(-pow(behind / (behind < 0.0 ? 0.07 : 0.30), 2.0));
  p.x += u_travel - u_sweep.y * 0.13 * crest;
  p.y += 0.05 * crest;

  // the page travels over the cloth as it scrolls
  p += vec2(0.10 * u_scroll, -0.52 * u_scroll);
  p += u_mouse * vec2(0.035, 0.025);

  float t = u_t;
  // far sheets, broad and dim, then near ones that let them through where they are dark
  vec4 far = sheets(p * 0.8 + vec2(3.1, 1.7) + vec2(0.0, 0.12 * u_scroll), t * 0.7, -0.42, 1.7, 1.0);
  vec4 near = sheets(p + u_mouse * vec2(0.03, 0.02), t, -0.80, 2.10, 0.0);
  vec3 col = far.rgb * vec3(1.0, 0.70, 0.95) * 0.32 * near.a * near.a + near.rgb * 1.45; // the far ones in the dusk: a little plum
  // cloth in less light has a deeper colour, not a greyer one: a dim peach is terracotta, never beige or brown
  float top = max(col.r, max(col.g, col.b));
  col = PAGE + mix(col, deeper(col), 0.42 * (1.0 - smoothstep(0.05, 0.75, top)));

  // the board: its light on the cloth near it
  vec2 fd = (uv - u_focus.xy) / max(u_focus.zw, vec2(0.05));
  float pool = exp(-dot(fd, fd) * 0.75) * u_near;
  float side = clamp(fd.x * 0.5 + 0.5, 0.0, 1.0);
  vec3 tint = side < 0.5 ? mix(u_tint[0], u_tint[1], side * 2.0) : mix(u_tint[1], u_tint[2], side * 2.0 - 1.0);
  float body = dot(near.rgb, vec3(0.4)) + 0.25 * (1.0 - near.a);
  tint *= vec3(1.0, 0.80, 0.66); // warm cloth gives back less of a blue light
  col += tint * pool * (0.012 + 0.22 * body) * u_energy;

  // a ring lights the sheets it passes
  col += ring * (0.10 + 0.9 * body);
  // and the crest of a change of page: the folds it lifts catch the light
  col += mix(PEACH, CREAM, crest * crest) * crest * (0.10 + 1.05 * body);
  col *= 1.0 + 1.1 * crest;

  // filmic shoulder: crests stay coloured instead of clipping to white
  col = col / (1.0 + 0.55 * max(col.r, max(col.g, col.b)));

  // text blocks: luminance is held under what their text needs, and the colour deepens with it
  float cap = u_cap;
  for (int i = 0; i < ${MAX_CALM}; i++) {
    if (u_calmCap[i] <= 0.0) continue;
    vec2 d = max(abs(uv - u_calm[i].xy) - u_calm[i].zw, 0.0) * vec2(asp, 1.0);
    cap = min(cap, u_calmCap[i] * pow(max(cap / u_calmCap[i], 1.0), smoothstep(0.0, 0.24, length(d)))); // in even steps to the eye
  }
  float lum = dot(col, vec3(0.2126, 0.7152, 0.0722));
  float knee = cap * 0.55;
  if (lum > knee) {
    float held = knee + (cap - knee) * (1.0 - exp(-(lum - knee) / (cap - knee)));
    col = mix(col, deeper(col) * vec3(1.0, 0.72, 1.05), 0.65 * (1.0 - held / lum)); // and leans to rose
    col *= held / dot(col, vec3(0.2126, 0.7152, 0.0722));
  }

  col = pow(col, vec3(1.0 / 2.2));
  col += (hash(gl_FragCoord.xy) - 0.5) / 200.0;
  o = vec4(col, 1.0);
}`;
