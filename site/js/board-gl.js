// The keyboard of the site (WebGL2, transparent canvas): the app's light keyboard, low porcelain caps on a plate in a white
// case, in warm light. A lit key colours its cap, the plate around it and the case beside it.
// Interface shared with board-2d.js: { kind, resize, draw(rgb, pressed), setLayout, destroy }, plus setSize(w, h) for a
// board that draws into an off-screen canvas (card-hub.js), and for a board that is part of a scene (scene/stage.js):
//   setView(view)            the camera (scene/camera.js), eased by the caller; `view.top`: the highest thing to keep in view
//   mouse                    [x, y] in -1..1: where the lights lean
//   keyAt(clientX, clientY, el)  the key under a point of the page, or -1; `el`: the element the picture is shown in
//   floorAt(clientX, clientY, el) that point on the plane of the key tops: [x, z] in key units from the board's middle, or null
//   screenOf(key, el)        the middle of a key's top on the screen, in CSS pixels
//   pointOf(x, y, z)         any point of the scene there; x and z count key units from the board's middle
//   drawStack({ rgb, pressed, at }, sheets)   one board with layers floating over it; no sheets: the board alone
//   drawBoards(items)        several boards on one floor: { rgb, pressed, at: [x, z], lift }, the furthest first
// createGLBoard returns null when WebGL2 is refused; the caller then falls back to the 2D board.

import { isSpaceSlot } from './space-bar.js';
import { createCamera } from './scene/camera.js';
import { LEGEND_FONT, drawLegend, isModifier } from './scene/legends.js';
import { capMesh, caseMesh, CAP_TOP, CASE, STRIDE } from './scene/meshes.js';
import { program } from './scene/program.js';
import * as glsl from './scene/shaders.js';

const MARGIN = 1.6; // key units of the light map past the keys
const MAP_SCALE = 14; // light map pixels per key unit
const CELL = 128; // legend atlas pixels per key unit
// The canvas is smaller than the screen where the GPU is slow: a mean gap of more than SLOW_MS between draws, over
// SLOW_DRAWS of them, takes the next budget.
const PIXELS = [2.8e6, 1.3e6, 5.5e5];
const SLOW_MS = 46;
const SLOW_DRAWS = 14;
const BAR = 5; // lights under a space bar at most (space-bar.js, scene/shaders.js)
const LINEAR = Float32Array.from({ length: 256 }, (_, i) => ((i / 255) ** 2.2));
/** The caps of a layout: every key is one, but the slots under a split space bar share a cap. `from`: its key indices. */
function capsOf(layout) {
  const caps = [];
  let bar = null;
  layout.keys.forEach((k, i) => {
    if (!isSpaceSlot(k.id)) {
      caps.push({ id: k.id, label: k.label || '', rect: k.rect, from: [i] });
      return;
    }
    if (!bar) {
      bar = { id: 'Space', label: '', rect: k.rect.slice(), from: [], lights: [] };
      caps.push(bar);
    }
    const right = Math.max(bar.rect[0] + bar.rect[2], k.rect[0] + k.rect[2]);
    bar.rect[0] = Math.min(bar.rect[0], k.rect[0]);
    bar.rect[2] = right - bar.rect[0];
    bar.from.push(i);
    bar.lights.push({ key: i, x: k.rect[0] + k.rect[2] / 2 });
  });
  bar?.lights.sort((a, b) => a.x - b.x);
  return caps;
}

// The legends of the caps, each in a cell of its key's shape.
function legendAtlas(caps) {
  const width = 2048;
  let x = 0;
  let y = 0;
  let row = 0;
  const cells = caps.map((c) => {
    const w = Math.ceil(c.rect[2] * CELL);
    const h = Math.ceil(c.rect[3] * CELL);
    if (x + w > width) { x = 0; y += row; row = 0; }
    const cell = { x, y, w, h };
    x += w;
    row = Math.max(row, h);
    return cell;
  });
  const cv = document.createElement('canvas');
  cv.width = width;
  cv.height = y + row;
  const g = cv.getContext('2d');
  g.fillStyle = '#fff';
  g.strokeStyle = '#fff';
  caps.forEach((c, i) => drawLegend(g, c, cells[i].x + cells[i].w / 2, cells[i].y + cells[i].h / 2, CELL * 0.215, cells[i].w - 34));
  return { canvas: cv, uv: cells.map((c) => [c.x / cv.width, c.y / cv.height, c.w / cv.width, c.h / cv.height]) };
}

// The board seen from the front and a little above, for a caller without a camera of its own: `margin` CSS pixels free
// around it, moved down by `lift` of the canvas height.
const plainView = (o, w, h) => ({ yaw: 0, pitch: 66, fov: 16, fit: 1 - (2 * o.margin) / w, maxH: 1 - (2 * o.margin) / h, anchor: [0, -2 * o.lift] });

// opts: view, margin (px) and lift (without a view), gain (strength of the key light), shadow, legends, `quality: 'card'`
// (many small boards), `preserve` (keep the drawing buffer: a canvas that is read by drawImage), onLost / onRestored.
export function createGLBoard(canvas, layout, opts = {}) {
  const o = { view: null, margin: 8, lift: 0, gain: 1, shadow: 0.62, legends: true, quality: 'full', preserve: false, onLost: null, onRestored: null, ...opts };
  const card = o.quality === 'card';
  const gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: true, powerPreference: 'low-power', preserveDrawingBuffer: o.preserve });
  if (!gl) return null;
  let progs;
  let caps;
  let buffers;
  let vaos;
  let atlas;
  let map;
  let counts;
  let dyn;
  let size; // [width, depth] of the keys
  let camera = null;
  let view = o.view;
  let lost = false;
  let gone = false;
  let fixed = null; // [w, h] of an off-screen canvas
  let budget = 0; // index in PIXELS
  let lastDraw = 0;
  let gaps = [];
  const mouse = [0, 0];
  const barLights = new Float32Array(BAR * 4); // the lights of a split space bar, left to right: rgb, x

  function attribute(prog, name, buffer, n, stride, offset, divisor) {
    const loc = prog.a(name);
    if (loc < 0) return;
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, n, gl.FLOAT, false, stride * 4, offset * 4);
    gl.vertexAttribDivisor(loc, divisor);
  }

  function solidAttributes(prog, mesh) {
    attribute(prog, 'a_corner', mesh.vb, 4, STRIDE, 0, 0);
    attribute(prog, 'a_ring', mesh.vb, 4, STRIDE, 4, 0);
    attribute(prog, 'a_normal', mesh.vb, 3, STRIDE, 8, 0);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, mesh.ib);
  }

  function upload(target, data) {
    const b = gl.createBuffer();
    gl.bindBuffer(target, b);
    gl.bufferData(target, data, gl.STATIC_DRAW);
    return b;
  }

  function vao(fill) {
    const v = gl.createVertexArray();
    gl.bindVertexArray(v);
    fill();
    gl.bindVertexArray(null);
    return v;
  }

  // Every GL object: made once, and again when a lost context comes back (they die with it).
  function init() {
    progs = {
      light: program(gl, glsl.LIGHT_VS, glsl.LIGHT_FS),
      cap: program(gl, glsl.CAP_VS, glsl.CAP_FS),
      body: program(gl, glsl.CASE_VS, glsl.CASE_FS),
      floor: program(gl, glsl.FLOOR_VS, glsl.FLOOR_FS),
      sheet: program(gl, glsl.SHEET_VS, glsl.SHEET_FS),
    };
    const mesh = (m) => {
      gl.bindVertexArray(null);
      return { vb: upload(gl.ARRAY_BUFFER, m.vertices), ib: upload(gl.ELEMENT_ARRAY_BUFFER, m.indices), n: m.indices.length };
    };
    buffers = { cap: mesh(capMesh(card ? 2 : 5)), body: mesh(caseMesh()), quad: upload(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1])) };
    atlas = gl.createTexture();
    map = null;
    vaos = null;
    setLayout(layout);
  }

  function setLayout(l) {
    layout = l;
    caps = capsOf(l);
    size = l.size;
    const keys = new Float32Array(caps.length * 4);
    const uvs = new Float32Array(caps.length * 4);
    const tones = new Float32Array(caps.length);
    const legends = o.legends ? legendAtlas(caps) : null;
    caps.forEach((c, i) => {
      const [x, y, w, h] = c.rect;
      keys.set([x + w / 2 - size[0] / 2, y + h / 2 - size[1] / 2, w, h], i * 4);
      if (legends) uvs.set(legends.uv[i], i * 4);
      tones[i] = c.lights ? -1 : isModifier(c.id) ? 1 : 0;
    });
    if (vaos) {
      for (const v of Object.values(vaos)) gl.deleteVertexArray(v);
      for (const b of [buffers.keys, buffers.uvs, buffers.tones, buffers.dyn]) gl.deleteBuffer(b);
    }
    buffers.keys = upload(gl.ARRAY_BUFFER, keys);
    buffers.uvs = upload(gl.ARRAY_BUFFER, uvs);
    buffers.tones = upload(gl.ARRAY_BUFFER, tones);
    dyn = new Float32Array(caps.length * 4);
    buffers.dyn = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffers.dyn);
    gl.bufferData(gl.ARRAY_BUFFER, dyn, gl.DYNAMIC_DRAW);
    counts = { caps: caps.length };
    const flat = (prog) => vao(() => {
      attribute(prog, 'a_c', buffers.quad, 2, 2, 0, 0);
      attribute(prog, 'a_key', buffers.keys, 4, 4, 0, 1);
      attribute(prog, 'a_dyn', buffers.dyn, 4, 4, 0, 1);
    });
    vaos = {
      light: flat(progs.light),
      sheet: flat(progs.sheet),
      floor: vao(() => attribute(progs.floor, 'a_c', buffers.quad, 2, 2, 0, 0)),
      body: vao(() => solidAttributes(progs.body, buffers.body)),
      cap: vao(() => {
        solidAttributes(progs.cap, buffers.cap);
        attribute(progs.cap, 'a_key', buffers.keys, 4, 4, 0, 1);
        attribute(progs.cap, 'a_uv', buffers.uvs, 4, 4, 0, 1);
        attribute(progs.cap, 'a_dyn', buffers.dyn, 4, 4, 0, 1);
        attribute(progs.cap, 'a_tone', buffers.tones, 1, 1, 0, 1);
      }),
    };
    print(legends);
    if (map) {
      gl.deleteTexture(map.texture);
      gl.deleteFramebuffer(map.target);
    }
    map = { w: Math.round((size[0] + 2 * MARGIN) * MAP_SCALE), h: Math.round((size[1] + 2 * MARGIN) * MAP_SCALE), texture: gl.createTexture(), target: gl.createFramebuffer() };
    gl.bindTexture(gl.TEXTURE_2D, map.texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, map.w, map.h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.bindFramebuffer(gl.FRAMEBUFFER, map.target);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, map.texture, 0);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    camera = null;
  }

  function print(legends) {
    gl.bindTexture(gl.TEXTURE_2D, atlas);
    if (legends) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, legends.canvas);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    const aniso = gl.getExtension('EXT_texture_filter_anisotropic');
    if (aniso) gl.texParameterf(gl.TEXTURE_2D, aniso.TEXTURE_MAX_ANISOTROPY_EXT, 8);
  }

  // A board in an off-screen canvas: the pixel size is given, not read from the layout of the page.
  function setSize(w, h) {
    fixed = [Math.max(1, Math.round(w)), Math.max(1, Math.round(h))];
    [canvas.width, canvas.height] = fixed;
    camera = null;
  }

  function resize() {
    if (fixed) return;
    const w = canvas.clientWidth || canvas.width;
    const h = canvas.clientHeight || canvas.height;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const scale = dpr * Math.min(1, Math.sqrt(PIXELS[budget] / Math.max(1, w * h * dpr * dpr)));
    const pw = Math.max(1, Math.round(w * scale));
    const ph = Math.max(1, Math.round(h * scale));
    if (canvas.width !== pw || canvas.height !== ph) {
      canvas.width = pw;
      canvas.height = ph;
    }
    camera = null;
  }

  function look() {
    camera ??= createCamera(view ?? plainView(o, fixed ? fixed[0] : canvas.clientWidth || canvas.width, fixed ? fixed[1] : canvas.clientHeight || canvas.height), { w: size[0] + 2 * CASE.pad, d: size[1] + 2 * CASE.pad, y0: CASE.y0, y1: view?.top ?? CAP_TOP }, canvas.width / canvas.height);
    return camera;
  }

  function setKeys(rgb, pressed) {
    caps.find((c) => c.lights)?.lights.slice(0, BAR).forEach(({ key, x }, i) => {
      for (let n = 0; n < 3; n++) barLights[i * 4 + n] = rgb ? LINEAR[rgb[key * 3 + n]] : 0;
      barLights[i * 4 + 3] = x - size[0] / 2;
    });
    caps.forEach((c, i) => {
      let r = 0;
      let g = 0;
      let b = 0;
      let down = 0;
      for (const k of c.from) {
        if (rgb) {
          r += LINEAR[rgb[k * 3]];
          g += LINEAR[rgb[k * 3 + 1]];
          b += LINEAR[rgb[k * 3 + 2]];
        }
        if (pressed) down = Math.max(down, pressed[k]);
      }
      const n = c.from.length;
      dyn[i * 4] = r / n;
      dyn[i * 4 + 1] = g / n;
      dyn[i * 4 + 2] = b / n;
      dyn[i * 4 + 3] = down;
    });
    gl.bindBuffer(gl.ARRAY_BUFFER, buffers.dyn);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, dyn);
  }

  function use(prog, cam) {
    gl.useProgram(prog.p);
    const u = prog.u;
    if (u.u_vp) gl.uniformMatrix4fv(u.u_vp, false, cam.vp);
    gl.uniform2f(u.u_size, size[0], size[1]);
    gl.uniform1f(u.u_margin, MARGIN);
    if (u.u_eye) gl.uniform3fv(u.u_eye, cam.eye);
    if (u.u_mouse) gl.uniform2f(u.u_mouse, mouse[0], mouse[1]);
    if (u.u_glow) gl.uniform1f(u.u_glow, o.gain);
    if (u.u_map) gl.uniform1i(u.u_map, 0);
    if (u.u_atlas) gl.uniform1i(u.u_atlas, 1);
    return u;
  }

  function lightMap(cam) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, map.target);
    gl.viewport(0, 0, map.w, map.h);
    gl.disable(gl.DEPTH_TEST);
    gl.clearColor(0, 0, 0, 0); // alpha: how much the caps shade the plate
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE);
    use(progs.light, cam);
    gl.bindVertexArray(vaos.light);
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, counts.caps);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, map.texture);
    gl.generateMipmap(gl.TEXTURE_2D);
  }

  function keepUp() {
    if (fixed) return;
    const t = performance.now();
    const gap = t - lastDraw;
    lastDraw = t;
    if (budget === PIXELS.length - 1 || gap > 1500) return;
    gaps.push(gap);
    if (gaps.length < SLOW_DRAWS) return;
    // the middle gap: one stall while the page loads is not a slow GPU
    const middle = gaps.sort((a, b) => a - b)[SLOW_DRAWS >> 1];
    gaps = [];
    if (middle > SLOW_MS) {
      budget++;
      resize();
    }
  }

  /** The key colours and the light map of one board, with the screen's viewport back after it. */
  function light({ rgb, pressed }, cam) {
    setKeys(rgb, pressed);
    lightMap(cam);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, atlas);
    gl.viewport(0, 0, canvas.width, canvas.height);
  }

  function drawFloor(cam) {
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const floor = use(progs.floor, cam);
    gl.uniform1f(floor.u_floor, CASE.y0 - 0.14);
    gl.uniform1f(floor.u_reach, 5);
    gl.uniform1f(floor.u_shadow, o.shadow);
    gl.uniform2f(floor.u_px, canvas.width, canvas.height);
    gl.bindVertexArray(vaos.floor);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  function drawSolids(cam) {
    gl.disable(gl.BLEND);
    gl.enable(gl.DEPTH_TEST);
    const body = use(progs.body, cam);
    gl.uniform2f(body.u_half, size[0] / 2 + CASE.pad, size[1] / 2 + CASE.pad);
    gl.bindVertexArray(vaos.body);
    gl.drawElements(gl.TRIANGLES, buffers.body.n, gl.UNSIGNED_SHORT, 0);
    const cap = use(progs.cap, cam);
    gl.uniform4fv(cap['u_bar[0]'], barLights);
    gl.uniform1i(cap.u_bars, Math.min(BAR, caps.find((c) => c.lights)?.lights.length ?? 0));
    gl.bindVertexArray(vaos.cap);
    gl.drawElementsInstanced(gl.TRIANGLES, buffers.cap.n, gl.UNSIGNED_SHORT, 0, counts.caps);
    gl.bindVertexArray(null);
    gl.disable(gl.DEPTH_TEST);
  }

  // All floors first: a board's shadow must not fall on the board beside it.
  function drawBoards(items) {
    if (lost) return;
    keepUp();
    const cam = look();
    const place = ({ at: [x, z] = [0, 0], lift = 0 }) => (x || z || lift ? cam.from(x, lift, z) : cam);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    for (const item of items) {
      light(item, cam);
      drawFloor(place({ at: item.at }));
    }
    for (const item of items) {
      if (items.length > 1) light(item, cam);
      drawSolids(place(item));
    }
  }

  const draw = (rgb, pressed) => drawBoards([{ rgb, pressed }]);

  // The board, and over it each sheet of `sheets` (lowest first): { rgb, y, alpha (0..1), hi (0..1) }.
  function drawStack(item, sheets) {
    if (lost) return;
    drawBoards([item]);
    const cam = item.at?.[0] ? look().from(item.at[0], 0, 0) : look();
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    for (const s of sheets) {
      if (s.alpha < 0.01) continue;
      setKeys(s.rgb, null);
      const u = use(progs.sheet, cam);
      gl.uniform1f(u.u_y, s.y);
      gl.uniform1f(u.u_alpha, s.alpha);
      gl.uniform1f(u.u_hi, s.hi);
      gl.uniform1f(u.u_pad, 0.2);
      gl.bindVertexArray(vaos.sheet);
      gl.uniform1f(u.u_slab, 1);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, 1);
      gl.uniform1f(u.u_slab, 0);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, counts.caps);
    }
    gl.bindVertexArray(null);
    gl.disable(gl.BLEND);
  }

  function floorAt(clientX, clientY, el = canvas) {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height) return null;
    return look().pick(((clientX - r.left) / r.width) * 2 - 1, 1 - ((clientY - r.top) / r.height) * 2, CAP_TOP * 0.9);
  }

  function keyAt(clientX, clientY, el = canvas) {
    const at = floorAt(clientX, clientY, el);
    if (!at) return -1;
    const x = at[0] + size[0] / 2;
    const y = at[1] + size[1] / 2;
    const cap = caps.find(({ rect }) => x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3]);
    return cap ? cap.from[0] : -1;
  }

  function pointOf(x, y, z, el = canvas) {
    const r = el.getBoundingClientRect();
    const [nx, ny] = look().project(x, y, z);
    return [r.left + ((nx + 1) / 2) * r.width, r.top + ((1 - ny) / 2) * r.height];
  }

  function screenOf(key, el = canvas) {
    const cap = caps.find((c) => c.from.includes(key));
    if (!cap) return pointOf(0, CAP_TOP, 0, el);
    const [x, y, w, h] = cap.rect;
    return pointOf(x + w / 2 - size[0] / 2, CAP_TOP, y + h / 2 - size[1] / 2, el);
  }

  function destroy() {
    gone = true;
    const ext = gl.getExtension('WEBGL_lose_context');
    if (ext) ext.loseContext();
  }

  try {
    init();
  } catch (e) {
    console.warn(e);
    return null;
  }
  // `onLost` / `onRestored` let the owner repaint or give up; the picture stays as it was while lost.
  canvas.addEventListener('webglcontextlost', (e) => {
    e.preventDefault();
    lost = true;
    if (gone) return;
    canvas.style.visibility = 'hidden'; // a lost context shows as a white rectangle
    if (o.onLost) o.onLost();
  });
  canvas.addEventListener('webglcontextrestored', () => {
    try {
      init();
    } catch {
      return; // still unusable: the owner's `onLost` timer gives up
    }
    lost = false;
    canvas.style.visibility = '';
    if (o.onRestored) o.onRestored();
  });
  // the page's font may arrive after the first legends were drawn
  if (o.legends && !document.fonts.check(LEGEND_FONT)) {
    document.fonts.load(LEGEND_FONT).then((faces) => {
      if (!faces.length || lost || gone) return;
      print(legendAtlas(caps));
      if (o.onRestored) o.onRestored();
    }).catch(() => {}); // no font file: the fallback's legends stay
  }
  return {
    kind: 'gl', mouse, resize, setSize, draw, drawBoards, drawStack, setLayout, keyAt, floorAt, screenOf, pointOf, destroy,
    get size() { return size; },
    setView(v) { view = v; camera = null; },
    get lost() { return lost; },
  };
}
