// Run `cargo xtask site` first, then `node site/js/site.check.mjs [chrome]`.
// Serves site/ under /led-setter/ (as GitHub Pages does), loads both pages in headless Chrome with the
// real engine and fails on: any console error, exception or failed request; a deep link or a malformed
// hash that does not open; a preset switch or a search that leaves previews behind; an engine clock that
// goes back; a key still held after the window loses focus; keys ignored after a click on a radio button;
// Back that leaves the page instead of closing the detail; the space bar of a 60 % board not pressed by the Space key;
// a key of the visitor's on a card or in the detail let go by a press the page makes itself; cards that stay blank; a ground
// that is flat, of one hue or without clean colour, on either page; a board of the home page that draws nothing. A second view of the site holds
// 48 presets (the real ones, copied under new ids, in memory) so that more cards than the live limit are on screen.
// No dependencies: it talks to Chrome over the DevTools protocol (Node 22 has WebSocket).
// Chrome: the argument, else $CHROME_PATH, else the usual install of the OS. Gives up after 240 s.
// SITE_CHECK_CPU_THROTTLE=<rate> runs every page <rate> times slower (a busy runner); 6 passes in about 110 s.

import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const siteDir = fileURLToPath(new URL('../', import.meta.url));
const types = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.jpg': 'image/jpeg', '.woff2': 'font/woff2' };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function findChrome() {
  const given = process.argv[2] || process.env.CHROME_PATH;
  if (given) return given;
  const files = {
    win32: ['C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', 'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe', 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'],
    darwin: ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'],
  }[process.platform];
  if (files) return files.find((f) => fs.existsSync(f));
  return ['google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser'].find((c) => spawnSync(c, ['--version']).status === 0);
}

// ---- static server ----------------------------------------------------------------------------------------------
const indexPath = ['gen/presets/index.json', 'samples/index.json'].map((f) => path.join(siteDir, f)).find((f) => fs.existsSync(f));
const indexJson = JSON.parse(fs.readFileSync(indexPath, 'utf8'));
const entries = indexJson.presets;
const ids = entries.map((e) => e.id);
const nameOf = (id) => entries.find((e) => e.id === id).name;
const COPIES = 8;
// The many-presets view, under /many/led-setter/: the same site with `COPIES` copies of every preset (ids `<id>-<n>`).
// Nothing is written: the index is made in memory and a copy's file is the original's.
const manyIndex = JSON.stringify({ ...indexJson, presets: entries.flatMap((e) => Array.from({ length: COPIES }, (_, n) => ({ ...e, id: `${e.id}-${n}`, name: `${e.name} ${n}` }))) });
const server = http.createServer((req, res) => {
  let rel = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  const many = rel.startsWith('/many/');
  if (many) rel = rel.slice('/many'.length);
  if (!rel.startsWith('/led-setter/')) { res.writeHead(404).end(); return; }
  rel = rel.slice('/led-setter'.length);
  if (many && rel === `/${path.relative(siteDir, indexPath).split(path.sep).join('/')}`) { res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' }).end(manyIndex); return; }
  if (many) rel = rel.replace(/^(\/(?:gen\/presets|samples)\/(?:profile|effect)\/[a-z0-9-]+)-\d+\.json$/, '$1.json');
  let file = path.resolve(siteDir, '.' + rel);
  if (!file.startsWith(path.resolve(siteDir) + path.sep)) { res.writeHead(403).end(); return; }
  if (rel.endsWith('/')) file = path.join(file, 'index.html');
  fs.readFile(file, (err, body) => {
    if (err) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-type': types[path.extname(file)] || 'application/octet-stream', 'cache-control': 'no-store' }).end(body);
  });
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const origin = `http://127.0.0.1:${server.address().port}`;
const base = `${origin}/led-setter/`;
const manyBase = `${origin}/many/led-setter/`;

// ---- Chrome -------------------------------------------------------------------------------------------------------
const chromeExe = findChrome();
if (!chromeExe) { console.error('no Chrome found: pass its path or set CHROME_PATH'); process.exit(2); }
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'site-check-'));
const chrome = spawn(chromeExe, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist', '--window-size=1400,1000', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
let finished = false;
function finish(code) {
  if (finished) return;
  finished = true;
  try { chrome.kill(); } catch { /* already gone */ }
  server.close();
  setTimeout(() => { try { fs.rmSync(profile, { recursive: true, force: true }); } catch { /* the browser still holds a file: the OS temp folder is cleaned later */ } process.exit(code); }, 500);
}
const hard = setTimeout(() => { console.error(`TIMEOUT after 240 s${chromeLog.trim() ? `\nChrome said:\n${chromeLog.trim()}` : ''}`); finish(2); }, 240000);
let chromeLog = ''; // what the browser says on its own (a GPU process that died, a tab that crashed), shown when a check fails
const wsUrl = await new Promise((resolve) => {
  let buf = '';
  chrome.stderr.on('data', (d) => { chromeLog = (chromeLog + d).slice(-3000); buf += d; const m = buf.match(/ws:\/\/\S+/); if (m) resolve(m[0]); });
  chrome.on('exit', () => resolve(null));
});
if (!wsUrl) { console.error('Chrome did not start'); finish(2); }

const ws = new WebSocket(wsUrl);
await new Promise((r) => ws.addEventListener('open', r));
let nextId = 0;
const pending = new Map();
const listeners = [];
ws.addEventListener('message', (e) => {
  const m = JSON.parse(e.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } else listeners.forEach((l) => l(m));
});
const send = (method, params = {}, sessionId) => new Promise((resolve) => {
  const id = ++nextId;
  pending.set(id, resolve);
  ws.send(JSON.stringify({ id, method, params, sessionId }));
});

// What the pages' engine does, counted at the wasm exports.
const INSTRUMENT = `(() => {
  const s = window.__site = { create: 0, destroy: 0, press: 0, render: 0, backwards: 0, lastLit: -1, lastPicture: 0, held: 0, heldKeys: [] };
  const lastT = new Map();
  const held = new Map();
  s.heldOn = () => []; // the keys held on the previews with that many keys: tells the boards of the grid from the opening's
  // the hero's preview is the one with a layer named 'Your keys'; lastLit alone may be of any board on the page
  const heroes = new Set();
  s.heroLit = -1;
  // every WebGL context the page makes: a page may hold at most 4 live ones
  const gl = new Set();
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
    const c = getContext.call(this, type, ...rest);
    if (c && /webgl/.test(type)) gl.add(c);
    return c;
  };
  s.contexts = () => [...gl].filter((c) => !c.isContextLost()).length;
  const inst = WebAssembly.instantiate;
  WebAssembly.instantiate = async function (...a) {
    const r = await inst.apply(this, a);
    const x = r.instance.exports;
    const w = { ...x };
    s.heldOn = (count) => [...held].flatMap(([h, k]) => (x.ls_key_count(h) === count ? [...k] : []));
    const created = (make) => (...v) => { const h = make(...v); if (h) { s.create++; lastT.delete(h); held.set(h, new Set()); if (new TextDecoder().decode(new Uint8Array(x.memory.buffer, v[0], v[1])).includes('"Your keys"')) heroes.add(h); else heroes.delete(h); } return h; };
    w.ls_create = created(x.ls_create);
    w.ls_create_fitted = created(x.ls_create_fitted);
    w.ls_destroy = (h) => { s.destroy++; lastT.delete(h); held.delete(h); s.held = [...held.values()].reduce((n, k) => n + k.size, 0); return x.ls_destroy(h); };
    w.ls_press = (h, i, d) => { s.press++; const k = held.get(h); if (k) { if (d) k.add(i); else k.delete(i); } s.held = [...held.values()].reduce((n, k2) => n + k2.size, 0); s.heldKeys = [...held.values()].flatMap((k2) => [...k2]); return x.ls_press(h, i, d); };
    w.ls_render = (h, t) => {
      s.render++;
      if (t < (lastT.get(h) ?? -Infinity)) s.backwards++;
      lastT.set(h, t);
      s.lastT = t;
      const p = x.ls_render(h, t);
      const rgb = new Uint8Array(x.memory.buffer, p, x.ls_key_count(h) * 3);
      let lit = 0;
      s.lastPicture = rgb.reduce((n, v) => (n * 31 + v) % 4294967291, 7);
      for (let i = 0; i < rgb.length; i += 3) if (rgb[i] + rgb[i + 1] + rgb[i + 2] > 6) lit++;
      s.lastLit = lit;
      if (heroes.has(h)) s.heroLit = lit;
      return p;
    };
    return { module: r.module, instance: { exports: w } };
  };
})();`;

// SITE_CHECK_CPU_THROTTLE=<rate>: every page runs <rate> times slower, as on a busy CI runner (default off)
const CPU_THROTTLE = Number(process.env.SITE_CHECK_CPU_THROTTLE) || 1;

// how many boards of the presets page's opening hold a preview (presets/shelf.js)
const opening = `(+document.querySelector('#shelf')?.dataset.previews || 0)`;

const VK = { Escape: 27, Enter: 13, ArrowDown: 40, ArrowUp: 38, Home: 36, End: 35 };

async function openPage(url, { reduced = false, viewport = null } = {}) {
  const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
  const { result: { sessionId } } = await send('Target.attachToTarget', { targetId, flatten: true });
  const S = (method, params) => send(method, params, sessionId);
  const problems = [];
  listeners.push((m) => {
    if (m.sessionId !== sessionId) return;
    const p = m.params;
    if (m.method === 'Runtime.consoleAPICalled' && ['error', 'assert', 'warning'].includes(p.type)) problems.push(`console.${p.type}: ${p.args.map((a) => a.value ?? a.description).join(' ')}`);
    if (m.method === 'Runtime.exceptionThrown') problems.push(`exception: ${p.exceptionDetails.exception?.description || p.exceptionDetails.text}`);
    if (m.method === 'Inspector.targetCrashed') problems.push('the page crashed');
    if (m.method === 'Log.entryAdded' && p.entry.level === 'error') problems.push(`log: ${p.entry.text} ${p.entry.url || ''}`);
    // Anything from another origin is answered empty, so the check needs no network.
    if (m.method === 'Fetch.requestPaused') {
      const own = p.request.url.startsWith(origin);
      if (own) S('Fetch.continueRequest', { requestId: p.requestId });
      else S('Fetch.fulfillRequest', { requestId: p.requestId, responseCode: 200, responseHeaders: [{ name: 'content-type', value: 'text/css' }], body: '' });
    }
  });
  await Promise.all(['Runtime.enable', 'Log.enable', 'Page.enable', 'Inspector.enable'].map((d) => S(d)));
  // a tab made while another closes may be put behind it: a hidden tab runs no animation frame and no intersection callback
  await S('Page.bringToFront');
  await S('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
  await S('Page.addScriptToEvaluateOnNewDocument', { source: INSTRUMENT });
  if (CPU_THROTTLE > 1) await S('Emulation.setCPUThrottlingRate', { rate: CPU_THROTTLE });
  if (reduced) await S('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  if (viewport) await S('Emulation.setDeviceMetricsOverride', { width: viewport[0], height: viewport[1], deviceScaleFactor: 1, mobile: false });
  // The tab's own about:blank can land after this navigation and cancel it: then the page is asked for again.
  const arrived = async () => {
    for (const end = Date.now() + 3000; Date.now() < end; await sleep(50)) {
      const r = await S('Runtime.evaluate', { expression: 'location.href', returnByValue: true });
      if (r.result?.result?.value !== 'about:blank') return true;
    }
    return false;
  };
  for (let tries = 0; tries < 5; tries++) {
    await S('Page.navigate', { url });
    if (await arrived()) break;
  }
  const ev = async (expr) => {
    const r = (await S('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result;
    if (r.exceptionDetails) throw new Error(`evaluate failed: ${r.exceptionDetails.text} ${expr}`);
    return r.result.value;
  };
  const page = {
    problems,
    ev,
    send: S,
    stats: () => ev('({...window.__site, live: __site.create - __site.destroy, contexts: __site.contexts()})'),
    // live engine previews equal the live cards on the grid and the boards of the opening (plus `extra`, the detail's own)
    liveIs: (extra = 0) => page.reaches(`live previews = live cards + the opening's + ${extra}`, `(__site.create - __site.destroy) === document.querySelectorAll('.pcard[data-live]').length + ${opening} + ${extra}`, 8000),
    // true when `expr` becomes truthy within `ms`, else false: what a check reports
    reaches: (what, expr, ms = 8000) => page.waitFor(what, expr, ms).then(() => true, () => false),
    async named(code) {
      await S('Input.dispatchKeyEvent', { type: 'rawKeyDown', code, key: code, windowsVirtualKeyCode: VK[code] });
      await S('Input.dispatchKeyEvent', { type: 'keyUp', code, key: code, windowsVirtualKeyCode: VK[code] });
    },
    async hover(sel) {
      await ev(`document.querySelector(${JSON.stringify(sel)}).scrollIntoView({ block: 'center', behavior: 'instant' })`);
      // aim when the scroll position has stood still for three reads
      for (let still = 0, last = -1; still < 3; await sleep(60)) {
        const now = await ev('scrollY');
        still = now === last ? still + 1 : 0;
        last = now;
      }
      const [x, y] = await ev(`(() => { const b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; })()`);
      await S('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    },
    // Polls `fn` (a page expression's value) until it is truthy; the answer is what happens, not how long it takes.
    async waitFor(what, expr, ms = 20000) {
      const end = Date.now() + ms;
      for (;;) {
        let v;
        try { v = await ev(expr); } catch { v = false; }
        if (v) return v;
        if (Date.now() > end) {
          // what the page says is the clue to a stall: its errors and the state a user would see
          // does this tab draw frames at all, and does a fresh observer see the first card (as the page's own should have)
          const probe = await ev(`new Promise((res) => {
            const out = { raf: false, io: null, rect: null, tool: null };
            const c = document.querySelector('.pcard');
            if (c) { const r = c.getBoundingClientRect(); out.rect = [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height), c.offsetParent !== null]; }
            const t = document.querySelector('#pr-tool');
            if (t) out.tool = getComputedStyle(t).display;
            requestAnimationFrame(() => { out.raf = true; });
            if (c) new IntersectionObserver((es) => { out.io = es[0].isIntersecting; }).observe(c);
            setTimeout(() => res(out), 1500);
          })`).catch((e) => e.message);
          const state = await ev(`JSON.stringify({ probe: ${JSON.stringify(probe)}, loading: document.querySelector('#pr-loading')?.textContent, toolHidden: document.querySelector('#pr-tool')?.hidden, steps: window.__presets?.trail.join('>'), hub: window.__presets?.hub(), cards: document.querySelectorAll('.pcard').length, live: document.querySelectorAll('.pcard[data-live]').length, w: innerWidth, ready: document.readyState, visible: document.visibilityState })`).catch((e) => e.message);
          throw new Error(`timed out waiting for ${what}: ${state}${problems.length ? ` (page: ${problems.join(' | ')})` : ''}`);
        }
        await sleep(50);
      }
    },
    // The engine has made no new preview for 600 ms: the page has drawn its thumbnails.
    async settled() {
      let seen = -1;
      let still = 0;
      while (still < 12) {
        const n = (await page.stats()).create;
        still = n === seen ? still + 1 : 0;
        seen = n;
        await sleep(50);
      }
    },
    async key(code, key, up = true) {
      const vk = key.toUpperCase().charCodeAt(0);
      await S('Input.dispatchKeyEvent', { type: 'keyDown', code, key, windowsVirtualKeyCode: vk });
      if (up) await S('Input.dispatchKeyEvent', { type: 'keyUp', code, key, windowsVirtualKeyCode: vk });
    },
    async clickAt(sel) {
      const [x, y] = await ev(`(() => { const b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; })()`);
      for (const type of ['mousePressed', 'mouseReleased']) await S('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
    },
    close: () => send('Target.closeTarget', { targetId }),
  };
  return page;
}

// ---- checks -------------------------------------------------------------------------------------------------------
let failed = 0;
function check(name, ok, detail = '') {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : `: ${detail}`}`);
  if (!ok) failed++;
}
const REACTIVE = 'effect/ember-ripple';
const none = (page) => check(`${page.name}: no console error, exception or failed request`, page.problems.length === 0, page.problems.join(' | '));

async function scenario(name, fn) {
  try { await fn(); } catch (e) { check(name, false, e.message); }
}

const CARD = (id) => `.pcard[data-id="${id}"]`;
const dataLive = `document.querySelectorAll('.pcard[data-live]').length`;
// card-hub.js: at most CAP cards hold a live preview, the ones nearest the middle of the screen; the rest on screen get a still frame
const CAP = 12;
const nearScreen = `[...document.querySelectorAll('.pcard')].filter((c) => { if (c.offsetParent === null) return false; const r = c.getBoundingClientRect(); return r.bottom > -60 && r.top < innerHeight + 60; })`;
const wantLive = `Math.min(${CAP}, ${nearScreen}.length)`;
// cards near the screen whose canvas holds no picture at all
const blankNear = `${nearScreen}.filter((c) => { const cv = c.querySelector('canvas'); const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; for (let i = 3; i < d.length; i += 4) if (d[i]) return false; return true; }).length`;
const ground = (p) => p.ev(`(() => { const d = document.querySelector('#ground-canvas').dataset; return { state: d.state, frames: +d.frames, sample: (d.sample || '').split(',').reduce((n, v) => n + (+v || 0), 0) }; })()`);

// The ground as the screen shows it, with the page's content hidden: a grid of 8x5 block averages in Oklab.
// span: lightest minus darkest block; hue: the widest angle between two coloured blocks; chroma: of the most coloured block; calm: the smallest span of
// any full-height window three blocks wide or any band two blocks high (a flat third).
async function groundLook(p) {
  await p.ev(`(() => { const s = document.createElement('style'); s.id = 'ground-only'; s.textContent = 'body > :not(.ground, .grain) { visibility: hidden !important } body > :not(.ground, .grain) * { visibility: hidden !important }'; document.head.append(s); return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); })()`);
  const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png' });
  await p.ev(`document.querySelector('#ground-only').remove()`);
  return p.ev(`(async () => {
    const img = new Image();
    img.src = 'data:image/png;base64,${data}';
    await img.decode();
    const c = new OffscreenCanvas(400, 250);
    const g = c.getContext('2d');
    g.imageSmoothingQuality = 'high';
    g.drawImage(img, 0, 0, 400, 250);
    const px = g.getImageData(0, 0, 400, 250).data;
    const lin = (v) => ((v / 255 + 0.055) / 1.055) ** 2.4;
    const blocks = [];
    for (let row = 0; row < 5; row++) for (let col = 0; col < 8; col++) {
      const sum = [0, 0, 0];
      for (let y = row * 50; y < row * 50 + 50; y++) for (let x = col * 50; x < col * 50 + 50; x++) for (let k = 0; k < 3; k++) sum[k] += px[(y * 400 + x) * 4 + k];
      const [r, gr, b] = sum.map((v) => lin(v / 2500));
      const l = Math.cbrt(0.4122 * r + 0.5363 * gr + 0.0514 * b);
      const m = Math.cbrt(0.2119 * r + 0.6807 * gr + 0.1074 * b);
      const s = Math.cbrt(0.0883 * r + 0.2817 * gr + 0.6300 * b);
      const A = 1.978 * l - 2.4286 * m + 0.4506 * s;
      const B = 0.0259 * l + 0.7828 * m - 0.8087 * s;
      blocks.push({ row, col, L: 0.2105 * l + 0.7936 * m - 0.0041 * s, C: Math.hypot(A, B), h: (Math.atan2(B, A) * 180) / Math.PI });
    }
    const spanOf = (list) => Math.max(...list.map((q) => q.L)) - Math.min(...list.map((q) => q.L));
    const coloured = blocks.filter((q) => q.C > 0.03);
    const hue = Math.max(0, ...coloured.flatMap((a) => coloured.map((q) => { const d = Math.abs(a.h - q.h); return Math.min(d, 360 - d); })));
    const windows = [0, 1, 2, 3, 4, 5].map((i) => blocks.filter((q) => q.col >= i && q.col < i + 3)).concat([0, 1, 2, 3].map((i) => blocks.filter((q) => q.row === i || q.row === i + 1)));
    const round = (v) => Math.round(v * 1000) / 1000;
    return { span: round(spanOf(blocks)), hue: Math.round(hue), chroma: round(Math.max(...blocks.map((q) => q.C))), calm: round(Math.min(...windows.map(spanOf))) };
  })()`);
}

// What the ground must be, on both pages: light and dark, more than one hue (from rose to honey: a brown cloth has one) and
// clean colour where it is strongest (a beige or a grey-brown has none).
const LEAST_SPAN = 0.2;
const LEAST_HUE = 14;
const LEAST_CHROMA = 0.08;

// The one background canvas: it draws a rich picture, and the page keeps to 4 live WebGL contexts.
async function backgroundOk(p, label) {
  // the canvas writes its frame count every 30 frames (and once at the first)
  await p.waitFor('the ground to draw', `(document.querySelector('#ground-canvas').dataset.frames || 0) >= 30`, 25000);
  const a = await ground(p);
  await p.waitFor('the ground to go on drawing', `+document.querySelector('#ground-canvas').dataset.frames > ${a.frames}`, 25000);
  check(`${label}: the background canvas draws (WebGL, not the CSS fallback)`, a.state === 'live' && a.sample > 0, JSON.stringify(a));
  const s = await p.stats();
  check(`${label}: at most 4 live WebGL contexts`, s.contexts >= 1 && s.contexts <= 4, `${s.contexts}`);
  const look = await groundLook(p);
  check(`${label}: the ground is not flat`, look.span >= LEAST_SPAN && look.hue >= LEAST_HUE && look.chroma >= LEAST_CHROMA && look.calm >= LEAST_SPAN / 5, JSON.stringify(look));
}

await scenario('presets grid', async () => {
  const p = await openPage(`${base}presets.html`);
  p.name = 'presets';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.settled();
  await backgroundOk(p, 'presets');
  check('presets: the opening plays a line of keyboards', await p.reaches('the opening', `${opening} > 0`), await p.ev('JSON.stringify(__presets.trail)'));
  const total = await p.ev(`document.querySelectorAll('.pcard').length`);
  check('presets: one card per preset', total === ids.length, `${total} cards, ${ids.length} presets`);
  check('presets: the grid has a count in each section header', await p.ev(`[...document.querySelectorAll('.pr-sec__h span')].every((s) => /^\\d+$/.test(s.textContent))`));
  check('presets: the cards near the screen (at most the live limit) hold a preview each, and nothing else does', await p.reaches('live cards', `${dataLive} === ${wantLive}`) && await p.liveIs(0), JSON.stringify(await p.stats()));
  check('presets: every card near the screen shows a picture', await p.reaches('no blank card', `${blankNear} === 0`), `${await p.ev(blankNear)} blank`);
  // the cards on screen animate: the engine is rendered on and the clock moves
  const r0 = (await p.stats()).render;
  check('presets: cards on screen animate', await p.reaches('the cards to animate', `__site.render > ${r0 + 20}`, 20000));
  check('presets: live contexts stay at 4 or fewer with the grid up', (await p.stats()).contexts <= 4, `${(await p.stats()).contexts}`);

  // a reactive card answers keys while the pointer is on it
  await p.hover(`${CARD(REACTIVE)} .pcard__btn`);
  await p.waitFor('the reactive card hovered', `document.querySelector('${CARD(REACTIVE)}').matches(':hover')`);
  check('presets: a reactive card shows its hint', await p.ev(`getComputedStyle(document.querySelector('${CARD(REACTIVE)} .pcard__hint')).display !== 'none'`));
  // the page lets go of its own presses within 140 ms: a key still down 400 ms later is the visitor's
  const board = await p.ev(`fetch('gen/layouts/generic/ansi-full.json').then((r) => r.json()).then((l) => ({ w: l.keys.findIndex((k) => k.id === 'KeyW'), count: l.keys.length }))`);
  await p.key('KeyW', 'w', false);
  await sleep(400);
  check('presets: a hovered reactive card takes the visitor\'s keys', await p.ev(`__site.heldOn(${board.count}).includes(${board.w})`), await p.ev(`JSON.stringify(__site.heldOn(${board.count}))`));
  await p.key('KeyW', 'w');

  // search and filters hide cards and give their previews back; no extra preview is left behind
  const type = (q) => p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = ${JSON.stringify(q)}; e.dispatchEvent(new Event('input')); })()`);
  await type('zzzz');
  check('presets: a search without a match hides every card and shows the note', await p.ev(`[...document.querySelectorAll('.pcard')].every((c) => c.hidden) && !document.querySelector('#pr-empty').hidden`));
  await p.waitFor('the previews to be given back', `${dataLive} === 0`);
  check('presets: hidden cards give their previews back', await p.liveIs(0), JSON.stringify(await p.stats()));
  const needle = nameOf(REACTIVE).toLowerCase();
  const hits = entries.filter((e) => [e.name, e.author, e.description, ...(e.tags || [])].join(' ').toLowerCase().includes(needle)).length;
  await type(needle);
  const shown = `[...document.querySelectorAll('.pcard')].filter((c) => !c.hidden).length`;
  check(`presets: a search for "${needle}" shows its ${hits} match(es) and live previews follow`, hits > 0 && await p.reaches('the matches live', `${shown} === ${hits} && ${dataLive} === ${wantLive}`) && await p.liveIs(0), `${await p.ev(shown)} shown, ${await p.ev(dataLive)} live`);
  await type('');
  check('presets: clearing the search brings every card back, live equals the cards near the screen', await p.reaches('every card back', `${shown} === ${total} && ${dataLive} === ${wantLive}`) && await p.liveIs(0));
  await p.ev(`scrollTo({ top: 0, behavior: 'instant' })`);
  await p.clickAt('input[name="kind"][value="effect"]');
  await p.waitFor('the effects only', `document.querySelector('#pr-sec-profile').closest('section').hidden`);
  await p.waitFor('the profile previews given back', `${dataLive} === ${wantLive} && !${nearScreen}.some((c) => c.dataset.id.startsWith('profile/'))`);
  check('presets: the kind filter leaves only the visible cards live', await p.liveIs(0));
  await p.clickAt('input[name="kind"][value="all"]');
  await p.waitFor('every card live again', `${dataLive} === ${wantLive}`);

  // pause the grid: nothing moves, the clock never goes back; play again
  // the click draws each card's still frame at once: count from the end of that task, no frame may follow
  const r1 = await p.ev(`(() => { document.querySelector('#pr-grid-pause').click(); return __site.render; })()`);
  await sleep(800);
  check('presets: the grid pause stops every card', (await p.stats()).render === r1, `${(await p.stats()).render - r1} frames while paused`);
  await p.ev(`document.querySelector('#pr-grid-pause').click()`);
  await p.waitFor('the cards to play again', `__site.render > ${r1 + 10}`);
  check('presets: the clock never went back', (await p.stats()).backwards === 0, `${(await p.stats()).backwards}`);
  none(p);
  await p.close();
});

await scenario('presets listbox', async () => {
  const p = await openPage(`${base}presets.html`);
  p.name = 'presets (listbox)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.settled();
  const btn = '#pr-lb .lb__btn';
  const first = await p.ev(`document.querySelector('${btn}').dataset.value`);
  check('presets: the board listbox starts on a generic board', /^generic\//.test(first), first);
  check('presets: the listbox is a button with the listbox popup', await p.ev(`(() => { const b = document.querySelector('${btn}'); return b.getAttribute('aria-haspopup') === 'listbox' && b.getAttribute('aria-expanded') === 'false'; })()`));
  await p.clickAt(btn);
  await p.waitFor('the popover', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'true' && !document.querySelector('#pr-lb .lb__pop').hidden`);
  check('presets: the popover has groups and options, generic boards first', await p.ev(`(() => { const g = [...document.querySelectorAll('#pr-lb [role=group]')]; return g.length >= 2 && /generic/i.test(g[0].textContent) && document.querySelectorAll('#pr-lb [role=option]').length > 4 && document.querySelectorAll('#pr-lb [role=option][aria-selected=true]').length === 1; })()`));
  const act = () => p.ev(`document.querySelector('#pr-lb [role=listbox]').getAttribute('aria-activedescendant')`);
  const a0 = await act();
  await p.named('ArrowDown');
  await p.named('ArrowDown');
  const a2 = await act();
  check('presets: the arrow keys move the active option', a2 && a2 !== a0, `${a0} -> ${a2}`);
  await p.named('End');
  const aEnd = await act();
  await p.named('Home');
  const aHome = await act();
  check('presets: Home and End jump to the ends', aEnd !== aHome && aHome === (await p.ev(`document.querySelector('#pr-lb [role=option]').id`)));
  await p.named('Escape');
  await p.waitFor('the popover closed', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'false'`);
  check('presets: Esc closes the listbox and returns the focus to its button', await p.ev(`document.activeElement === document.querySelector('${btn}')`));
  check('presets: Esc on the listbox leaves the page (no dialog) as it was', first === (await p.ev(`document.querySelector('${btn}').dataset.value`)));

  // choose another board with the keyboard
  await p.named('ArrowDown'); // from the button: opens
  await p.waitFor('the popover', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'true'`);
  await p.named('ArrowDown');
  await p.named('Enter');
  await p.waitFor('another board', `document.querySelector('${btn}').dataset.value !== ${JSON.stringify(first)}`);
  await p.settled();
  check('presets: Enter chooses the board, the popover closes', await p.ev(`document.querySelector('${btn}').getAttribute('aria-expanded') === 'false'`));
  check('presets: a new board rebuilds the cards\' previews, no more', await p.liveIs(0), JSON.stringify(await p.stats()));
  await p.ev(`document.querySelector('${btn}').click()`);
  await p.waitFor('the popover', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'true'`);
  await p.clickAt('#pr-dock .field'); // outside click
  check('presets: an outside click closes the listbox', await p.reaches('the popover closed by an outside click', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'false'`));

  // type-ahead: a Space inside a word extends the search; it does not choose
  await p.ev(`document.querySelector('${btn}').click()`);
  await p.waitFor('the popover', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'true'`);
  const before = await p.ev(`document.querySelector('${btn}').dataset.value`);
  await p.key('KeyG', 'g');
  await p.key('Space', ' ');
  check('presets: Space after a letter extends the type-ahead and chooses nothing', await p.ev(`document.querySelector('${btn}').getAttribute('aria-expanded') === 'true' && document.querySelector('${btn}').dataset.value === ${JSON.stringify(before)}`));
  await p.named('Escape');
  await p.waitFor('the popover closed', `document.querySelector('${btn}').getAttribute('aria-expanded') === 'false'`);

  // with the detail open: exactly one more preview than the cards, also after a board change
  await p.ev(`document.querySelector('${CARD(ids[0])} .pcard__btn').click()`);
  await p.waitFor('the detail', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(ids[0]))}`);
  await p.settled();
  check('presets: the open detail holds one preview besides the cards\'', await p.liveIs(1), JSON.stringify(await p.stats()));
  await p.ev(`document.querySelector('#pr-dialog').close()`);
  await p.waitFor('the detail closed', `!document.querySelector('#pr-dialog').open`);
  await p.ev(`document.querySelector('${btn}').click()`);
  await p.named('End');
  await p.named('Enter');
  await p.waitFor('the last board', `document.querySelector('${btn}').dataset.value !== ${JSON.stringify(first)}`);
  await p.ev(`document.querySelector('${CARD(ids[1])} .pcard__btn').click()`);
  await p.waitFor('the detail', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(ids[1]))}`);
  await p.settled();
  check('presets: a board change with the detail open leaves one preview for it', await p.liveIs(1), JSON.stringify(await p.stats()) + ' ' + await p.ev(`JSON.stringify({ cards: document.querySelectorAll('.pcard[data-live]').length, open: document.querySelector('#pr-dialog').open, name: document.querySelector('#pr-name').textContent, layout: document.querySelector('#pr-lb .lb__btn').dataset.value })`));
  none(p);
  await p.close();
});

await scenario('presets deep link', async () => {
  const p = await openPage(`${base}presets.html#${REACTIVE}`);
  p.name = 'presets (deep link)';
  await p.waitFor('the deep-linked preset', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.settled();
  check('presets: the deep link opens the detail, no error shown', await p.ev(`document.querySelector('#pr-error').hidden && document.querySelector('#pr-hint').textContent !== ''`));
  check('presets: only the cards and the detail\'s board hold a preview', await p.liveIs(1), JSON.stringify(await p.stats()));
  check('presets: at most 4 live WebGL contexts with the detail open', (await p.stats()).contexts <= 4, `${(await p.stats()).contexts}`);

  // switch presets while it is open: no preview is left behind
  for (let k = 0; k < 3; k++) {
    for (const id of ids) {
      await p.ev(`document.querySelector('${CARD(id)} .pcard__btn').click()`);
      await p.waitFor(id, `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(id))}`);
    }
  }
  await p.settled();
  check(`presets: ${3 * ids.length} switches leave one preview for the detail`, await p.liveIs(1), JSON.stringify(await p.stats()));
  check('presets: the hash follows the selection', (await p.ev('location.hash')) === `#${ids.at(-1)}`);

  // pause on a reactive preset after presses: the engine clock must not go back, and nothing stays lit
  await p.ev(`document.querySelector('${CARD(REACTIVE)} .pcard__btn').click()`);
  await p.waitFor('the reactive preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  // paused before any key: the still picture of this preset, lit by the page's own presses
  const clean = await p.ev(`(() => { document.querySelector('#pr-pause').click(); const s = { picture: __site.lastPicture, lit: __site.lastLit }; document.querySelector('#pr-pause').click(); return s; })()`);
  await p.waitFor('the preset past its still frame', '__site.lastT > 2500');
  for (const [code, key] of [['KeyW', 'w'], ['KeyA', 'a'], ['KeyS', 's']]) await p.key(code, key);
  await p.waitFor('a ripple', '__site.lastLit > 0');
  // read in the click's own task: no frame of another preview can come between the click and the read
  const s = await p.ev(`(() => { document.querySelector('#pr-pause').click(); return { lit: __site.lastLit, picture: __site.lastPicture, held: __site.held, backwards: __site.backwards, render: __site.render }; })()`);
  check('presets: pause shows the preset lit and clean of the visitor\'s keys', clean.lit > 0 && s.picture === clean.picture && s.held === 0 && s.backwards === 0, JSON.stringify({ clean, s }));
  await p.ev(`document.querySelector('#pr-pause').click()`);
  await p.waitFor('playing again', `__site.render > ${s.render}`);

  // a key held while the window loses focus is released
  await p.key('KeyW', 'w', false);
  await p.waitFor('the key held', '__site.held >= 1');
  await p.ev(`window.dispatchEvent(new Event('blur'))`);
  await p.waitFor('every key released after blur', '__site.held === 0', 5000).catch(() => {});
  check('presets: blur releases the held keys', (await p.stats()).held === 0, `held ${(await p.stats()).held}`);
  check('presets: the clock never went back', (await p.stats()).backwards === 0, `${(await p.stats()).backwards}`);

  // Esc closes the detail, the focus goes back to its card and the preview is given back
  await p.named('Escape');
  check('presets: Esc closes the detail', await p.reaches('the detail closed', `!document.querySelector('#pr-dialog').open`));
  await p.waitFor('the close handler', `location.hash === ''`, 3000).catch(() => {});
  check('presets: the focus returns to the card that opened it', await p.ev(`document.activeElement && document.activeElement.closest('.pcard') && document.activeElement.closest('.pcard').dataset.id === ${JSON.stringify(REACTIVE)}`));
  check('presets: closing the detail clears the hash', (await p.ev('location.hash')) === '');
  await p.settled();
  check('presets: closing the detail gives its preview back', await p.liveIs(0), JSON.stringify(await p.stats()));
  none(p);
  await p.close();
});

// The page presses a key by itself now and then on a reactive preset (the ghost) and lets go 140 ms later: Pause in that
// window must not leave the key down in the still frame. Read in the same task as the click, so no frame can come between.
await scenario('presets pause on a ghost press', async () => {
  const p = await openPage(`${base}presets.html#${REACTIVE}`);
  p.name = 'presets (pause on a ghost press)';
  await p.waitFor('the deep-linked preset', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.settled();
  const clean = await p.ev(`(() => { document.querySelector('#pr-pause').click(); const s = __site.lastPicture; document.querySelector('#pr-pause').click(); return s; })()`);
  const r = await p.ev(`new Promise((res, rej) => {
    const end = performance.now() + 15000;
    const look = () => {
      if (__site.held > 0) { document.querySelector('#pr-pause').click(); res({ picture: __site.lastPicture, held: __site.heldKeys.length }); }
      else if (performance.now() > end) rej(new Error('the page never pressed a key by itself'));
      else setTimeout(look, 0);
    };
    look();
  })`);
  check('presets: pause during a key the page pressed itself shows the clean still frame', r.picture === clean && r.held === 0, `picture ${r.picture}, clean ${clean}, held ${r.held}`);
  none(p);
  await p.close();
});

await scenario('presets scrolled', async () => {
  const p = await openPage(`${base}presets.html`, { viewport: [390, 640] });
  p.name = 'presets (phone)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden`);
  // a phone shows a card without a scroll: cards only play on screen, and the toolbar must not fill the screen
  const tops = await p.ev(`Object.fromEntries(['#shelf', '#pr-dock', '#tag-filter', '.pcard'].map((s) => { const r = document.querySelector(s).getBoundingClientRect(); return [s, [Math.round(r.top), Math.round(r.bottom)]]; }))`);
  const firstTop = tops['.pcard'][0];
  check('presets: on a phone the first card starts within the screen', firstTop < 640 - 40, `the first card starts ${firstTop} px down a 640 px screen: ${JSON.stringify(tops)}`);
  await p.waitFor('the cards on screen', `${dataLive} > 0`);
  await p.settled();
  const total = await p.ev(`document.querySelectorAll('.pcard').length`);
  const [firstId, lastId] = await p.ev(`(() => { const c = document.querySelectorAll('.pcard'); return [c[0].dataset.id, c[c.length - 1].dataset.id]; })()`);
  const atTop = await p.ev(`${dataLive}`);
  check('presets: on a phone only the cards near the screen are live', atTop < total && atTop === (await p.ev(wantLive)), `${atTop} live, ${await p.ev(wantLive)} wanted, ${total} cards`);
  await p.ev(`document.querySelector('${CARD(lastId)}').scrollIntoView({ block: 'center' })`);
  await p.waitFor('the cards at the end', `[...document.querySelectorAll('.pcard[data-live]')].some((c) => c.dataset.id === ${JSON.stringify(lastId)})`);
  await p.waitFor('the cards left behind to give their previews back', `![...document.querySelectorAll('.pcard[data-live]')].some((c) => c.dataset.id === ${JSON.stringify(firstId)})`);
  check('presets: cards scrolled off give their previews back, live stays bounded', (await p.ev(`${dataLive}`)) < total && await p.liveIs(0), JSON.stringify(await p.stats()));
  check('presets: the opening gives its previews back once it is off screen', await p.reaches('the opening', `${opening} === 0`));
  check('presets: the cards scrolled off keep their last picture', await p.ev(`(() => { const c = document.querySelector('${CARD(firstId)} canvas'); return c.width > 0 && c.getContext('2d').getImageData(0, 0, c.width, c.height).data.some((v, i) => i % 4 !== 3 && v > 8); })()`));
  none(p);
  await p.close();
});

await scenario('reduced motion', async () => {
  const p = await openPage(`${base}presets.html`, { reduced: true });
  p.name = 'presets (reduced motion)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.settled();
  check('presets (reduced motion): the grid pause starts pressed', await p.ev(`document.querySelector('#pr-grid-pause').getAttribute('aria-pressed') === 'true'`));
  const r0 = (await p.stats()).render;
  await sleep(600);
  check('presets (reduced motion): the cards are still pictures', (await p.stats()).render === r0, `${(await p.stats()).render - r0} frames`);
  const g0 = await ground(p);
  await sleep(600);
  check('presets (reduced motion): the background is a still gradient', (await ground(p)).frames === g0.frames, `${g0.frames} -> ${(await ground(p)).frames}`);
  await p.clickAt('input[name="kind"][value="effect"]');
  await p.waitFor('the radio button focused', `document.activeElement && document.activeElement.type === 'radio'`);
  await p.clickAt('input[name="kind"][value="all"]');
  await p.waitFor('the cards live again', `${dataLive} === ${wantLive}`);
  // a still grid still answers a reactive card's keys: the press reaches the engine and is drawn
  await p.hover(`${CARD(REACTIVE)} .pcard__btn`);
  await p.waitFor('the reactive card hovered', `document.querySelector('${CARD(REACTIVE)}').matches(':hover')`);
  const c0 = await p.stats();
  await p.key('KeyW', 'w');
  await p.key('KeyA', 'a');
  check('presets (reduced motion): a press on a card of the still grid reaches the engine and is drawn', await p.reaches('the press', `__site.press >= ${c0.press + 4} && __site.render > ${c0.render}`, 5000), JSON.stringify(await p.stats()));
  none(p);
  await p.close();

  const q = await openPage(`${base}presets.html#${REACTIVE}`, { reduced: true });
  q.name = 'presets (reduced motion, detail)';
  await q.waitFor('the deep-linked preset', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await q.settled();
  check('presets (reduced motion): the detail board starts paused', await q.ev(`document.querySelector('#pr-pause').getAttribute('aria-pressed') === 'true'`));
  await q.ev('document.activeElement.blur()');
  const s1 = await q.stats();
  await q.key('KeyD', 'd', false);
  await q.waitFor('the press reaches the engine', `__site.press > ${s1.press}`, 3000).catch(() => {});
  await q.waitFor('the press is drawn', `__site.render > ${s1.render}`, 3000).catch(() => {});
  const s2 = await q.stats();
  check('presets (reduced motion): a press on a paused board is drawn', s2.press > s1.press && s2.render > s1.render, `${s2.press - s1.press} presses, ${s2.render - s1.render} renders`);
  none(q);
  await q.close();

  const h = await openPage(`${base}index.html`, { reduced: true });
  h.name = 'home (reduced motion)';
  await h.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
  await h.settled();
  check('home (reduced motion): the pause button starts pressed', await h.ev(`document.querySelector('#motion-toggle').getAttribute('aria-pressed') === 'true'`));
  const [h0, hg0] = [await h.stats(), await ground(h)];
  await sleep(600);
  check('home (reduced motion): the ground and the boards are still pictures', hg0.state === 'live' && (await ground(h)).frames === hg0.frames && (await h.stats()).render === h0.render && h0.heroLit > 0, JSON.stringify({ ...hg0, lit: h0.heroLit }));
  none(h);
  await h.close();
});

await scenario('presets history', async () => {
  const p = await openPage(`${base}presets.html`);
  p.name = 'presets (history)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.settled();
  const open = async (id) => {
    await p.ev(`document.querySelector('${CARD(id)} .pcard__btn').click()`);
    await p.waitFor('the detail', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(id))}`);
  };
  await open(ids[0]);
  await open(ids[1]); // a switch inside the open detail replaces the entry
  await p.ev('history.back()');
  check('presets: Back closes the open detail and stays on the page', await p.reaches('the detail closed', `!document.querySelector('#pr-dialog').open && location.hash === '' && /presets\\.html$/.test(location.pathname)`), await p.ev('location.href'));
  await open(ids[0]);
  await p.named('Escape');
  check('presets: Esc closes the detail and the page is still there', await p.reaches('the detail closed', `!document.querySelector('#pr-dialog').open && location.hash === ''`));
  none(p);
  await p.close();
});

await scenario('presets board errors', async () => {
  const p = await openPage(`${base}presets.html`);
  p.name = 'presets (board load)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.settled();
  // a board whose file is gone: the listbox goes back to the board in use and the message shows beside it
  await p.ev(`(() => { const f = window.fetch; window.fetch = (u, ...a) => (String(u).includes('wooting/one-ansi') ? Promise.reject(new TypeError('offline')) : f(u, ...a)); })()`);
  const btn = '#pr-lb .lb__btn';
  const first = await p.ev(`document.querySelector('${btn}').dataset.value`);
  await p.ev(`document.querySelector('${btn}').click()`);
  await p.ev(`document.querySelector('.lb__opt[data-id="wooting/one-ansi"]').click()`);
  check('presets: a board that fails to load shows an alert and the listbox keeps the board in use', await p.reaches('the alert', `(() => { const e = document.querySelector('#pr-board-error'); return !e.hidden && e.getBoundingClientRect().height > 0 && e.getAttribute('role') === 'alert' && document.querySelector('${btn}').dataset.value === ${JSON.stringify(first)}; })()`), await p.ev(`document.querySelector('${btn}').dataset.value`));
  none(p);
  await p.close();
});

// More cards on screen than the live limit: the others hold a still picture; a new board draws them again.
await scenario('presets many', async () => {
  const p = await openPage(`${manyBase}presets.html`, { viewport: [1920, 2400] });
  p.name = 'presets (48 presets)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.settled();
  const total = await p.ev(`document.querySelectorAll('.pcard').length`);
  // the effects are the small cards: enough of them fit on this screen
  await p.ev(`document.querySelector('#pr-sec-effect').scrollIntoView({ block: 'start', behavior: 'instant' })`);
  await p.settled();
  const near = await p.ev(`${nearScreen}.length`);
  check('presets (48): more cards are near the screen than the live limit', total === entries.length * COPIES && near > CAP, `${total} cards, ${near} near the screen`);
  check(`presets (48): ${CAP} cards are live, no more`, await p.reaches('the live cards', `${dataLive} === ${CAP}`) && await p.liveIs(0), `${await p.ev(dataLive)} live`);
  check('presets (48): every card near the screen shows a picture, the live ones too', await p.reaches('no blank card', `${blankNear} === 0`), `${await p.ev(blankNear)} of ${near} blank`);
  const btn = '#pr-lb .lb__btn';
  await p.ev(`document.querySelector('${btn}').click()`);
  await p.ev(`document.querySelector('.lb__opt[data-id="generic/ansi-60"]').click()`);
  await p.waitFor('the board', `document.querySelector('${btn}').dataset.value === 'generic/ansi-60'`);
  await p.settled();
  check('presets (48): a new board draws the cards beyond the live limit again', await p.reaches('no blank card', `${blankNear} === 0 && ${dataLive} === ${CAP}`), `${await p.ev(blankNear)} blank, ${await p.ev(dataLive)} live`);
  check('presets (48): the cards hold the new board\'s size', await p.ev(`[...document.querySelectorAll('.pcard canvas')].every((c) => c.width === document.querySelector('.pcard canvas').width)`));
  none(p);
  await p.close();
});

// 60 / 80 % boards have the slots `Space.1..5` and no `Space`: the Space key presses the bar, on a card and in the detail.
// The engine lights all five slots for a press on one (native test in effects); here the page only has to send it.
// SHOT_DIR=<folder> also saves a picture of the card and of the detail board.
await scenario('space bar', async () => {
  const layoutId = 'wooting/60he-ansi';
  const btn = '#pr-lb .lb__btn';
  const p = await openPage(`${base}presets.html`);
  p.name = 'presets (space bar)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  await p.ev(`document.querySelector('${btn}').click()`);
  await p.ev(`document.querySelector('.lb__opt[data-id="${layoutId}"]').click()`);
  await p.waitFor('the 60 % layout', `document.querySelector('${btn}').dataset.value === ${JSON.stringify(layoutId)}`);
  await p.settled();
  const slots = await p.ev(`fetch('gen/layouts/${layoutId}.json').then((r) => r.json()).then((l) => ({ bar: l.keys.flatMap((k, i) => (/^Space\\.\\d$/.test(k.id) ? [i] : [])), space: l.keys.some((k) => k.id === 'Space'), count: l.keys.length }))`);
  const first = slots.bar[0];
  check('space bar: the layout has five slots and no Space key', slots.bar.length === 5 && !slots.space);
  // The page's own presses are released within 140 ms: the first slot still held 400 ms later is the visitor's.
  const pressed = async () => {
    await p.key('Space', ' ', false);
    await p.waitFor('the press reaches the engine', `__site.heldKeys.includes(${first})`, 3000).catch(() => false);
    await sleep(400);
    return (await p.stats()).heldKeys.includes(first);
  };
  const shot = async (sel, name) => {
    if (!process.env.SHOT_DIR) return;
    const { x, y, width, height } = await p.ev(`(() => { const b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return { x: b.x + scrollX, y: b.y + scrollY, width: b.width, height: b.height }; })()`);
    const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png', clip: { x, y, width, height, scale: 2 } });
    fs.writeFileSync(path.join(process.env.SHOT_DIR, name), Buffer.from(data, 'base64'));
  };

  await p.hover(`${CARD(REACTIVE)} .pcard__btn`);
  await p.waitFor('the reactive card hovered', `document.querySelector('${CARD(REACTIVE)}').matches(':hover')`);
  check('space bar: the Space key presses the hovered card', await pressed(), `held keys ${JSON.stringify((await p.stats()).heldKeys)}`);
  await shot(`${CARD(REACTIVE)} canvas`, 'space-bar-card.png');
  await p.key('Space', ' ');

  // The visitor presses the key the page is pressing by itself on that card at that moment and holds it while the page's
  // presses go on for a whole round: it stays down until the visitor lets go. The pointer rests on the card's name, on no key.
  // It is the only card, so that every key held on this board is one of its own.
  await p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = ${JSON.stringify(nameOf(REACTIVE))}; e.dispatchEvent(new Event('input')); })()`);
  await p.waitFor('the one card live', `${dataLive} === 1`);
  await p.hover(`${CARD(REACTIVE)} .pcard__text`);
  await p.waitFor('no key held', `__site.heldOn(${slots.count}).length === 0`);
  const cardKept = await p.ev(`new Promise((res, rej) => {
    const key = (type) => document.body.dispatchEvent(new KeyboardEvent(type, { code: 'Space', key: ' ', bubbles: true }));
    const down = () => __site.heldOn(${slots.count});
    const end = performance.now() + 40000;
    let held = false;
    let others = 0; // presses of the page after its pause, while the visitor holds the bar
    let was = 0;
    const look = () => {
      const now = down();
      if (!held && now.includes(${first})) { held = true; key('keydown'); }
      else if (held) {
        if (!now.includes(${first})) return res({ others, kept: false });
        if (now.length > was) others++;
        was = now.length;
        if (others > 8) { key('keyup'); return res({ others, kept: true, after: down().includes(${first}) }); }
      }
      if (performance.now() > end) return rej(new Error(held ? 'the page stopped pressing keys: ' + others : 'the page never pressed the bar by itself'));
      setTimeout(look, 0);
    };
    look();
  })`);
  check('space bar: a key the visitor holds on a hovered card is not let go by the page\'s own presses', cardKept.kept && !cardKept.after, JSON.stringify(cardKept));

  await p.ev(`document.querySelector('${CARD(REACTIVE)} .pcard__btn').click()`);
  await p.waitFor('the detail', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.settled();
  await p.ev('document.activeElement.blur()');
  // the visitor presses the key the page is pressing by itself at that moment: it stays down until the visitor lets go
  const kept = await p.ev(`new Promise((res, rej) => {
    const key = (type) => document.body.dispatchEvent(new KeyboardEvent(type, { code: 'Space', key: ' ', bubbles: true }));
    const end = performance.now() + 15000;
    const look = () => {
      if (__site.heldKeys.includes(${first})) {
        key('keydown');
        const from = __site.render;
        const after = () => { if (__site.render < from + 16) return setTimeout(after, 20); const held = __site.heldKeys.includes(${first}); key('keyup'); res(held); };
        after();
      } else if (performance.now() > end) rej(new Error('the page never pressed the bar by itself'));
      else setTimeout(look, 0);
    };
    look();
  })`);
  check('space bar: a press during the page\'s own press of the same key stays down', kept);
  check('space bar: the Space key presses the detail preview', await pressed(), `held keys ${JSON.stringify((await p.stats()).heldKeys)}`);
  await shot('#pr-board', 'space-bar.png');
  await p.key('Space', ' ');
  none(p);
  await p.close();
});
await scenario('malformed hash', async () => {
  const p = await openPage(`${base}presets.html#%E0%A4%A`);
  p.name = 'presets (malformed hash)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
  check('presets: a malformed hash opens nothing and shows the grid', await p.ev(`!document.querySelector('#pr-dialog').open && document.querySelectorAll('.pcard').length > 0`));
  none(p);
  await p.close();
});

await scenario('home', async () => {
  const p = await openPage(`${base}index.html`);
  p.name = 'home';
  await p.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
  await p.waitFor('frames', '__site.render > 30');
  await backgroundOk(p, 'home');
  // one button stops everything that moves by itself: the boards and the ground
  const motionPressed = `document.querySelector('#motion-toggle').getAttribute('aria-pressed')`;
  check('home: the pause button starts unpressed', (await p.ev(motionPressed)) === 'false');
  await p.ev(`document.querySelector('#motion-toggle').click()`);
  await p.settled();
  const still = await p.stats();
  const groundStill = await ground(p);
  await sleep(700);
  check('home: pause stops the boards and the ground', (await p.ev(motionPressed)) === 'true' && (await p.stats()).render === still.render && (await ground(p)).frames === groundStill.frames, `${(await p.stats()).render - still.render} renders`);
  check('home: pausing shows a still frame', still.backwards === 0 && still.heroLit > 0, `clock went back ${still.backwards} times, ${still.heroLit} keys lit`);
  await p.key('KeyG', 'g');
  check('home: a key press on a still board reaches the engine and is drawn', await p.reaches('the press', `__site.press >= ${still.press + 2} && __site.render > ${still.render}`, 5000), JSON.stringify(await p.stats()));
  await p.ev(`document.querySelector('#motion-toggle').click()`);
  const r = (await p.stats()).render;
  await p.waitFor('frames after play', `__site.render > ${r + 10}`);
  check('home: resuming keeps the clock forward', (await p.stats()).backwards === 0);
  const s0 = await p.stats();
  await p.key('KeyF', 'f');
  check('home: a real key plays the hero board', await p.reaches('the press', `__site.press >= ${s0.press + 2}`, 5000));

  // every section's board draws while it is on screen, and boards left behind give their context and preview back
  const silent = [];
  let most = 0;
  let mostLive = 0;
  for (const sel of ['#layers-board', '#effects-board', '#file-board', '#tray-board', '#install-board', '#close-board']) {
    await p.ev(`document.querySelector('${sel}').scrollIntoView({ block: 'center', behavior: 'instant' })`);
    // the boards of the last section stop first: what is rendered after that is this one's
    await sleep(300);
    if (sel === '#install-board') {
      // this one has no preset until the visitor agrees to the download
      await p.ev(`document.querySelector('#install-agree').click()`);
      check('home: agreeing to the download lights the keyboard of the last step', await p.reaches('the lit board', `__site.lastLit > 0 && /fetched/i.test(document.querySelector('#install-status').textContent)`));
    }
    const from = await p.ev(`__site.render`);
    if (!(await p.reaches(sel, `__site.render > ${from + 3}`, 12000))) silent.push(sel);
    const now = await p.stats();
    most = Math.max(most, now.contexts);
    mostLive = Math.max(mostLive, now.live);
  }
  check('home: the board of every section draws', silent.length === 0, silent.join(', '));
  check('home: at most 4 live WebGL contexts at every section', most <= 4, `${most}`);
  check('home: previews stay few at every section', mostLive <= 8, `live ${mostLive}`);
  check('home: previews of the hero, the window and the cards are all that is live', (await p.stats()).live <= 8, `live ${(await p.stats()).live}`);
  // the page names no vendor but in the answer built from the provider catalog
  await p.waitFor('the vendors', `document.querySelector('#vendors').textContent.length > 0`);
  const text = await p.ev(`(() => { const c = document.documentElement.cloneNode(true); c.querySelector('#vendors').remove(); c.querySelectorAll('script, style').forEach((n) => n.remove()); return c.textContent + [...c.querySelectorAll('[aria-label], [alt], meta[content]')].map((n) => n.getAttribute('aria-label') || n.getAttribute('alt') || n.getAttribute('content')).join(' '); })()`);
  check('home: no vendor name outside the data-driven answer', !/wooting/i.test(text), (text.match(/.{0,30}wooting.{0,30}/i) || [''])[0]);
  check('home: the vendor answer comes from the catalog', /wooting/i.test(await p.ev(`document.querySelector('#vendors').textContent`)) === /wooting/i.test(fs.readFileSync(path.join(siteDir, 'gen/catalog.json'), 'utf8')));
  none(p);
  await p.close();
});

for (const file of ['index.html', 'presets.html']) check(`${file} names no vendor (what is said of vendors comes from the catalog)`, !/wooting/i.test(fs.readFileSync(path.join(siteDir, file), 'utf8')));

clearTimeout(hard);
if (failed && chromeLog.trim()) console.log(`\nChrome said:\n${chromeLog.trim()}`);
console.log(failed ? `\n${failed} check(s) failed` : '\nsite check passed');
finish(failed ? 1 : 0);
