// The site under test and the browser that looks at it: a static server, headless Chrome over the DevTools protocol, and
// what a check needs of a page. Importing this starts both; `done()` ends them.

import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { INSTRUMENT } from './instrument.mjs';

export const siteDir = fileURLToPath(new URL('../../', import.meta.url));
const types = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.jpg': 'image/jpeg', '.woff2': 'font/woff2' };
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** The groups of site.check.mjs; any other argument is the Chrome to use. */
export const GROUPS = ['pages', 'effects', 'presets', 'presets-more'];

function findChrome() {
  const given = process.argv.slice(2).find((a) => !GROUPS.includes(a)) || process.env.CHROME_PATH;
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
export const entries = indexJson.presets;
export const ids = entries.map((e) => e.id);
export const nameOf = (id) => entries.find((e) => e.id === id).name;
// at least 264 cards (and at least 2 of each preset): many times the live limit, whatever the size of the library
export const COPIES = Math.max(2, Math.ceil(264 / entries.length));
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
export const origin = `http://127.0.0.1:${server.address().port}`;
export const base = `${origin}/led-setter/`;
/** The pages in the order of the navigation: the id of the section, and its file. */
export const PAGES = ['home', 'layers', 'effects', 'presets', 'share', 'tray', 'install', 'questions'].map((id) => ({ id, file: id === 'home' ? 'index.html' : `${id}.html` }));
export const manyBase = `${origin}/many/led-setter/`;

// ---- Chrome -------------------------------------------------------------------------------------------------------
const chromeExe = findChrome();
if (!chromeExe) { console.error('no Chrome found: pass its path or set CHROME_PATH'); process.exit(2); }
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'site-check-'));
// WebGL on the GPU on a Windows desktop (software rendering takes most of the cores); SwiftShader on CI and elsewhere
const chrome = spawn(chromeExe, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--no-sandbox', ...(process.platform === 'win32' && !process.env.CI ? ['--enable-gpu', '--use-angle=d3d11'] : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader']), '--ignore-gpu-blocklist', '--window-size=1400,1000', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
let finished = false;
function finish(code) {
  if (finished) return;
  finished = true;
  try { chrome.kill(); } catch { /* already gone */ }
  server.close();
  setTimeout(() => { try { fs.rmSync(profile, { recursive: true, force: true }); } catch { /* the browser still holds a file: the OS temp folder is cleaned later */ } process.exit(code); }, 500);
}
const hard = setTimeout(() => { console.error(`TIMEOUT after 540 s${chromeLog.trim() ? `\nChrome said:\n${chromeLog.trim()}` : ''}`); finish(2); }, 540000); // under the 10 minutes of a CI job: the run says what it saw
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

// SITE_CHECK_CPU_THROTTLE=<rate>: every page runs <rate> times slower, as on a busy CI runner (default off)
const CPU_THROTTLE = Number(process.env.SITE_CHECK_CPU_THROTTLE) || 1;

const VK = { Escape: 27, Enter: 13, ArrowDown: 40, ArrowUp: 38, ArrowRight: 39, Home: 36, End: 35 };

// how many boards of the presets page's opening hold a preview (presets/shelf.js)
export const opening = `(+document.querySelector('#shelf')?.dataset.previews || 0)`;

// `hold(url)`: true for a request of the site that gets no answer (a line too slow to deliver it) until `page.unhold()`.
// `fail(url)`: true for one the server cannot give. `before`: a script that runs ahead of the page's own.
export async function openPage(url, { reduced = false, viewport = null, hold = null, fail = null, before = '' } = {}) {
  const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
  const { result: { sessionId } } = await send('Target.attachToTarget', { targetId, flatten: true });
  const S = (method, params) => send(method, params, sessionId);
  const problems = [];
  const requests = []; // every address asked for
  const held = []; // the requests `hold` keeps back
  listeners.push((m) => {
    if (m.sessionId !== sessionId) return;
    const p = m.params;
    if (m.method === 'Runtime.consoleAPICalled' && ['error', 'assert', 'warning'].includes(p.type)) problems.push(`console.${p.type}: ${p.args.map((a) => a.value ?? a.description).join(' ')}`);
    if (m.method === 'Runtime.exceptionThrown') problems.push(`exception: ${p.exceptionDetails.exception?.description || p.exceptionDetails.text}`);
    if (m.method === 'Inspector.targetCrashed') problems.push('the page crashed');
    if (m.method === 'Log.entryAdded' && p.entry.level === 'error') problems.push(`log: ${p.entry.text} ${p.entry.url || ''}`);
    // Anything from another origin is answered empty, so the check needs no network.
    if (m.method === 'Fetch.requestPaused') {
      requests.push(p.request.url);
      const own = p.request.url.startsWith(origin);
      if (own && hold?.(p.request.url)) held.push(p.requestId);
      else if (own && fail?.(p.request.url)) S('Fetch.fulfillRequest', { requestId: p.requestId, responseCode: 503 });
      else if (own) S('Fetch.continueRequest', { requestId: p.requestId });
      else S('Fetch.fulfillRequest', { requestId: p.requestId, responseCode: 200, responseHeaders: [{ name: 'content-type', value: 'text/css' }], body: '' });
    }
  });
  await Promise.all(['Runtime.enable', 'Log.enable', 'Page.enable', 'Inspector.enable'].map((d) => S(d)));
  // a tab made while another closes may be put behind it: a hidden tab runs no animation frame and no intersection callback
  await S('Page.bringToFront');
  await S('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
  await S('Page.addScriptToEvaluateOnNewDocument', { source: INSTRUMENT });
  if (before) await S('Page.addScriptToEvaluateOnNewDocument', { source: before });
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
    requests,
    ev,
    send: S,
    unhold: () => Promise.all(held.splice(0).map((requestId) => S('Fetch.continueRequest', { requestId }))),
    stats: () => ev('({...window.__site, live: __site.create - __site.destroy, contexts: __site.contexts()})'),
    /** A click on the page's link in the navigation, and the page is there with nothing of the old one left. */
    async go(id) {
      await ev(`document.querySelector('[data-nav="${id}"]').click()`);
      await page.waitFor(`the page ${id}`, `document.documentElement.dataset.page === '${id}' && !document.querySelector('[data-leaving]')`);
    },
    /** Every page is made and prepared (js/app.js). */
    ready: () => page.waitFor('every page made', `document.documentElement.dataset.ready !== undefined`, 60000),
    resize: (width, height) => S('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false }),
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
          const state = await ev(`JSON.stringify({ page: document.documentElement.dataset.page, made: document.documentElement.dataset.ready !== undefined, probe: ${JSON.stringify(probe)}, loading: document.querySelector('#pr-loading')?.textContent, toolHidden: document.querySelector('#pr-tool')?.hidden, steps: window.__presets?.trail.join('>'), hub: window.__presets?.hub(), ground: { ...document.querySelector('#ground-canvas')?.dataset, draws: window.__site?.ground }, cards: document.querySelectorAll('.pcard').length, live: document.querySelectorAll('.pcard[data-live]').length, w: innerWidth, ready: document.readyState, visible: document.visibilityState })`).catch((e) => e.message);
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
    // the key comes up while a modifier is held
    async release(code, key, modifiers) {
      await S('Input.dispatchKeyEvent', { type: 'keyUp', code, key, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0), modifiers });
    },
    async clickAt(sel) {
      // aim once it stands: an entrance (the detail's bar slides up) would carry it from under the pointer
      const [x, y] = await ev(`(async () => {
        const el = document.querySelector(${JSON.stringify(sel)});
        const moving = document.getAnimations().filter((a) => a.playState === 'running' && a.effect.getComputedTiming().endTime < Infinity && a.effect.target?.contains(el));
        await Promise.all(moving.map((a) => a.finished.catch(() => {})));
        const b = el.getBoundingClientRect();
        return [b.x + b.width / 2, b.y + b.height / 2];
      })()`);
      for (const type of ['mousePressed', 'mouseReleased']) await S('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
    },
    close: () => send('Target.closeTarget', { targetId }),
  };
  return page;
}

// ---- checks -------------------------------------------------------------------------------------------------------
let failed = 0;
export function check(name, ok, detail = '') {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : `: ${detail}`}`);
  if (!ok) failed++;
}

export const none = (page) => check(`${page.name}: no console error, exception or failed request`, page.problems.length === 0, page.problems.join(' | '));

export async function scenario(name, fn) {
  try { await fn(); } catch (e) { check(name, false, e.message); }
}

export function done() {
  clearTimeout(hard);
  if (failed && chromeLog.trim()) console.log(`\nChrome said:\n${chromeLog.trim()}`);
  console.log(failed ? `\n${failed} check(s) failed` : '\nsite check passed');
  finish(failed ? 1 : 0);
}
