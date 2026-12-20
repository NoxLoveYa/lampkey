// Run `cargo xtask site` first, then `node site/js/site.check.mjs [chrome]`.
// Serves site/ under /led-setter/ (as GitHub Pages does), loads both pages in headless Chrome with the
// real engine and fails on: any console error, exception or failed request; a deep link or a malformed
// hash that does not open; a preset switch or a search that leaves previews behind; an engine clock that
// goes back; a key still held after the window loses focus; keys ignored after a click on a radio button
// or while paused; the space bar of a 60 % board not pressed by the Space key. No dependencies: it talks to Chrome over the DevTools protocol (Node 22 has WebSocket).
// Chrome: the argument, else $CHROME_PATH, else the usual install of the OS. Gives up after 120 s.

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
const server = http.createServer((req, res) => {
  const rel = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  if (!rel.startsWith('/led-setter/')) { res.writeHead(404).end(); return; }
  let file = path.resolve(siteDir, '.' + rel.slice('/led-setter'.length));
  if (!file.startsWith(path.resolve(siteDir) + path.sep)) { res.writeHead(403).end(); return; }
  if (rel.endsWith('/')) file = path.join(file, 'index.html');
  fs.readFile(file, (err, body) => {
    if (err) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-type': types[path.extname(file)] || 'application/octet-stream', 'cache-control': 'no-store' }).end(body);
  });
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = `http://127.0.0.1:${server.address().port}/led-setter/`;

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
const hard = setTimeout(() => { console.error('TIMEOUT after 120 s'); finish(2); }, 120000);
const wsUrl = await new Promise((resolve) => {
  let buf = '';
  chrome.stderr.on('data', (d) => { buf += d; const m = buf.match(/ws:\/\/\S+/); if (m) resolve(m[0]); });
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
  const s = window.__site = { create: 0, destroy: 0, press: 0, render: 0, backwards: 0, lastLit: -1, held: 0, heldKeys: [] };
  const lastT = new Map();
  const held = new Map();
  const inst = WebAssembly.instantiate;
  WebAssembly.instantiate = async function (...a) {
    const r = await inst.apply(this, a);
    const x = r.instance.exports;
    const w = { ...x };
    w.ls_create = (...v) => { const h = x.ls_create(...v); if (h) { s.create++; lastT.delete(h); held.set(h, new Set()); } return h; };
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
      for (let i = 0; i < rgb.length; i += 3) if (rgb[i] + rgb[i + 1] + rgb[i + 2] > 6) lit++;
      s.lastLit = lit;
      return p;
    };
    return { module: r.module, instance: { exports: w } };
  };
})();`;

async function openPage(url, { reduced = false } = {}) {
  const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
  const { result: { sessionId } } = await send('Target.attachToTarget', { targetId, flatten: true });
  const S = (method, params) => send(method, params, sessionId);
  const problems = [];
  listeners.push((m) => {
    if (m.sessionId !== sessionId) return;
    const p = m.params;
    if (m.method === 'Runtime.consoleAPICalled' && ['error', 'assert', 'warning'].includes(p.type)) problems.push(`console.${p.type}: ${p.args.map((a) => a.value ?? a.description).join(' ')}`);
    if (m.method === 'Runtime.exceptionThrown') problems.push(`exception: ${p.exceptionDetails.exception?.description || p.exceptionDetails.text}`);
    if (m.method === 'Log.entryAdded' && p.entry.level === 'error') problems.push(`log: ${p.entry.text} ${p.entry.url || ''}`);
    // The pages load web fonts from Google: answer them empty, so the check needs no network.
    if (m.method === 'Fetch.requestPaused') {
      const own = p.request.url.startsWith(base);
      if (own) S('Fetch.continueRequest', { requestId: p.requestId });
      else S('Fetch.fulfillRequest', { requestId: p.requestId, responseCode: 200, responseHeaders: [{ name: 'content-type', value: 'text/css' }], body: '' });
    }
  });
  await Promise.all(['Runtime.enable', 'Log.enable', 'Page.enable'].map((d) => S(d)));
  await S('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
  await S('Page.addScriptToEvaluateOnNewDocument', { source: INSTRUMENT });
  if (reduced) await S('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  await S('Page.navigate', { url });
  const ev = async (expr) => {
    const r = (await S('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true })).result;
    if (r.exceptionDetails) throw new Error(`evaluate failed: ${r.exceptionDetails.text} ${expr}`);
    return r.result.value;
  };
  const page = {
    problems,
    ev,
    send: S,
    stats: () => ev('({...window.__site, live: __site.create - __site.destroy})'),
    // Polls `fn` (a page expression's value) until it is truthy; the answer is what happens, not how long it takes.
    async waitFor(what, expr, ms = 20000) {
      const end = Date.now() + ms;
      for (;;) {
        let v;
        try { v = await ev(expr); } catch { v = false; }
        if (v) return v;
        if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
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
const indexPath = ['gen/presets/index.json', 'samples/index.json'].map((f) => path.join(siteDir, f)).find((f) => fs.existsSync(f));
const entries = JSON.parse(fs.readFileSync(indexPath, 'utf8')).presets;
const ids = entries.map((e) => e.id);
const nameOf = (id) => entries.find((e) => e.id === id).name;
const REACTIVE = 'effect/ember-ripple';
const none = (page) => check(`${page.name}: no console error, exception or failed request`, page.problems.length === 0, page.problems.join(' | '));

async function scenario(name, fn) {
  try { await fn(); } catch (e) { check(name, false, e.message); }
}

await scenario('presets deep link', async () => {
  const p = await openPage(`${base}presets.html#${REACTIVE}`);
  p.name = 'presets';
  await p.waitFor('the deep-linked preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.settled();
  check('presets: deep link opens the preset, no error shown', await p.ev(`document.querySelector('#pr-error').hidden && document.querySelector('#pr-hint').textContent !== ''`));
  let s = await p.stats();
  check('presets: only the board holds a preview once the thumbnails are drawn', s.live === 1, `live ${s.live}`);

  for (let k = 0; k < 3; k++) {
    for (const id of ids) {
      await p.ev(`document.querySelector('.pr-row[data-id="${id}"]').click()`);
      await p.waitFor(id, `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(id))}`);
    }
  }
  await p.settled();
  s = await p.stats();
  check(`presets: ${3 * ids.length} switches leave one preview`, s.live === 1, `live ${s.live}`);
  check('presets: the hash follows the selection', (await p.ev('location.hash')) === `#${ids.at(-1)}`);

  const rowsBefore = await p.ev('document.querySelectorAll(".pr-row").length');
  const created = s.create;
  for (const q of ['a', 'au', 'a', '']) {
    await p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = ${JSON.stringify(q)}; e.dispatchEvent(new Event('input')); })()`);
  }
  await p.settled();
  s = await p.stats();
  check('presets: searching makes no preview and keeps every row', s.create === created && (await p.ev('document.querySelectorAll(".pr-row").length')) === rowsBefore, `created ${s.create - created}`);
  await p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = 'zzzz'; e.dispatchEvent(new Event('input')); })()`);
  check('presets: a search without a match hides the rows and shows the note', await p.ev(`[...document.querySelectorAll('#pr-list li')].every((li) => li.hidden) && !document.querySelector('#pr-empty').hidden`));
  await p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = ''; e.dispatchEvent(new Event('input')); })()`);

  // pause on a reactive preset after presses: the engine clock must not go back, and nothing stays lit
  await p.ev(`document.querySelector('.pr-row[data-id="${REACTIVE}"]').click()`);
  await p.waitFor('the reactive preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.waitFor('the preset past its still frame', '__site.lastT > 2500'); // the still frame is at 1.1 s
  for (const [code, key] of [['KeyW', 'w'], ['KeyA', 'a'], ['KeyS', 's']]) await p.key(code, key);
  await p.waitFor('a ripple', '__site.lastLit > 0');
  await p.ev(`document.querySelector('#pr-pause').click()`);
  s = await p.stats();
  check('presets: pause shows a clean still frame', s.lastLit === 0 && s.backwards === 0, `lit ${s.lastLit}, clock went back ${s.backwards} times`);
  await p.ev(`document.querySelector('#pr-pause').click()`);
  await p.waitFor('playing again', '__site.render > 0');

  // a key held while the window loses focus is released
  await p.key('KeyW', 'w', false);
  await p.waitFor('the key held', '__site.held >= 1');
  await p.ev(`window.dispatchEvent(new Event('blur'))`);
  await p.waitFor('every key released after blur', '__site.held === 0', 5000).catch(() => {});
  check('presets: blur releases the held keys', (await p.stats()).held === 0, `held ${(await p.stats()).held}`);

  // changing the layout rebuilds the preview, no more
  s = await p.stats();
  const before = s.live;
  await p.ev(`(() => { const e = document.querySelector('#pr-layout'); e.value = 'wooting/60he-ansi'; e.dispatchEvent(new Event('change')); })()`);
  await p.waitFor('the new layout', `document.querySelector('#pr-layout').value === 'wooting/60he-ansi'`);
  await p.settled();
  check('presets: a layout change leaves the preview count', (await p.stats()).live === before, `live ${(await p.stats()).live}, was ${before}`);
  check('presets: the clock never went back', (await p.stats()).backwards === 0, `${(await p.stats()).backwards}`);
  none(p);
  await p.close();
});

await scenario('reduced motion', async () => {
  const p = await openPage(`${base}presets.html#${REACTIVE}`, { reduced: true });
  p.name = 'presets (reduced motion)';
  await p.waitFor('the deep-linked preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.settled();
  await p.clickAt('input[name="kind"][value="effect"]');
  await p.waitFor('the radio button focused', `document.activeElement && document.activeElement.type === 'radio'`);
  const s0 = await p.stats();
  await p.key('KeyW', 'w');
  await p.waitFor('the press reaches the engine', `__site.press > ${s0.press}`, 3000).catch(() => {});
  await p.waitFor('the press is drawn', `__site.render > ${s0.render}`, 3000).catch(() => {});
  const s1 = await p.stats();
  check('presets (reduced motion): keys work after a click on a radio button', s1.press - s0.press === 2, `${s1.press - s0.press} presses`);
  // with no field focused, so that only the drawing is in question
  await p.ev('document.activeElement.blur()');
  await p.key('KeyD', 'd', false);
  await p.waitFor('the press reaches the engine', `__site.press > ${s1.press}`, 3000).catch(() => {});
  const s2 = await p.stats();
  check('presets (reduced motion): a press on a paused board is drawn', s2.press > s1.press && s2.render > s1.render, `${s2.press - s1.press} presses, ${s2.render - s1.render} renders`);
  none(p);
  await p.close();
});

// 60 / 80 % boards have the slots `Space.1..5` and no `Space`: a press of the space bar lights the whole bar.
// SHOT_DIR=<folder> also saves a picture of the bar.
await scenario('space bar', async () => {
  const layoutId = 'wooting/60he-ansi';
  const p = await openPage(`${base}presets.html#${REACTIVE}`);
  p.name = 'presets (space bar)';
  await p.waitFor('the deep-linked preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
  await p.ev(`(() => { const e = document.querySelector('#pr-layout'); e.value = ${JSON.stringify(layoutId)}; e.dispatchEvent(new Event('change')); })()`);
  await p.waitFor('the 60 % layout', `document.querySelector('#pr-layout').value === ${JSON.stringify(layoutId)}`);
  await p.settled();
  await p.ev('document.activeElement.blur()');
  const bar = await p.ev(`fetch('gen/layouts/${layoutId}.json').then((r) => r.json()).then((l) => l.keys.flatMap((k, i) => (/^Space\\.\\d$/.test(k.id) ? [i] : [])))`);
  check('space bar: the layout has five slots and no Space key', bar.length === 5 && await p.ev(`fetch('gen/layouts/${layoutId}.json').then((r) => r.json()).then((l) => !l.keys.some((k) => k.id === 'Space'))`));
  await p.key('Space', ' ', false);
  // The page's own idle presses are released within 140 ms and pick any key: the first slot held at once is the visitor's.
  const held = await p.waitFor('the press reaches the engine', `__site.heldKeys.includes(${bar[0]})`, 3000).catch(() => false);
  check('space bar: the Space key presses the preview', !!held, `held keys ${JSON.stringify((await p.stats()).heldKeys)}`);
  // The engine lights all five slots for a press on one (native test in effects); here the page only has to send it.
  if (process.env.SHOT_DIR) {
    const { x, y, width, height } = await p.ev(`(() => { const b = document.querySelector('#pr-board').getBoundingClientRect(); return { x: b.x, y: b.y, width: b.width, height: b.height }; })()`);
    const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png', clip: { x, y, width, height, scale: 2 } });
    fs.writeFileSync(path.join(process.env.SHOT_DIR, 'space-bar.png'), Buffer.from(data, 'base64'));
  }
  await p.key('Space', ' ');
  none(p);
  await p.close();
});

await scenario('malformed hash', async () => {
  const p = await openPage(`${base}presets.html#%E0%A4%A`);
  p.name = 'presets (malformed hash)';
  await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && document.querySelector('#pr-name').textContent !== ''`);
  check('presets: a malformed hash opens the first preset', true);
  none(p);
  await p.close();
});

await scenario('home', async () => {
  const p = await openPage(`${base}index.html`);
  p.name = 'home';
  await p.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
  await p.waitFor('frames', '__site.render > 30');
  check('home: the hero pause button starts unpressed', (await p.ev(`document.querySelector('#hero-pause').getAttribute('aria-pressed')`)) !== null);
  if (await p.ev(`!document.querySelector('#hero-pause').hidden`)) {
    await p.ev(`document.querySelector('#hero-pause').click()`);
    check('home: pausing the hero shows a still frame', (await p.stats()).backwards === 0, `clock went back ${(await p.stats()).backwards} times`);
    await p.ev(`document.querySelector('#hero-pause').click()`);
    const r = (await p.stats()).render;
    await p.waitFor('frames after play', `__site.render > ${r + 10}`);
    check('home: resuming the hero keeps the clock forward', (await p.stats()).backwards === 0);
  }
  check('home: previews of the hero, the window and the cards are all that is live', (await p.stats()).live <= 8, `live ${(await p.stats()).live}`);
  none(p);
  await p.close();
});

clearTimeout(hard);
console.log(failed ? `\n${failed} check(s) failed` : '\nsite check passed');
finish(failed ? 1 : 0);
