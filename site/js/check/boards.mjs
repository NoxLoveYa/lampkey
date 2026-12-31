// The site's keyboard on every page but the presets: still under reduced motion, one pause button for all that moves, a board
// that plays on each page with few previews and contexts, a flat one without WebGL, and no vendor name of its own.

import fs from 'node:fs';
import path from 'node:path';
import { PAGES, base, check, none, openPage, scenario, siteDir, sleep } from './harness.mjs';
import { backgroundOk, ground } from './ground.mjs';

// lit keys of the effects board: the effect's layer is the first and named after it, the layers section's sheets are capitalised
const effectLit = (type) => `__site.litOf('"layers":[{"name":"${type}"').some((n) => n > 0)`;
// longer than the page rests between two of the keys it types by itself: a page that still types is caught
const REST = 2000;
/** How many presses the engine gets while nobody touches the page. */
async function untouched(p) {
  await p.settled();
  const from = (await p.stats()).press;
  await sleep(REST);
  return (await p.stats()).press - from;
}
const pressedPause = `document.querySelector('#motion-toggle').getAttribute('aria-pressed')`;
// keeps the large keyboard's WebGL context as `__board`, to lose it
const KEEP_BOARD = `(() => { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (type, ...rest) { const c = get.call(this, type, ...rest); if (/webgl/.test(type) && this.closest('#board')) window.__board = c; return c; }; })()`;
const NO_WEBGL = `(() => { const get = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (type, ...rest) { return /webgl/.test(type) ? null : get.call(this, type, ...rest); }; })()`;
// The browser says a frame late that something is on the screen again, seconds late on a busy machine: here it never does
// once `__holdSeen` is set. `__boardGone`: it has said that the large keyboard is not.
const NEVER_SEEN_AGAIN = `{ const IO = IntersectionObserver; window.IntersectionObserver = class extends IO { constructor(cb, o) { super((es, io) => { const last = es.at(-1); if (window.__holdSeen && last.isIntersecting) return; cb(es, io); if (!last.isIntersecting && last.target.closest('#board')) window.__boardGone = true; }, o); } }; }`;

/** How many pixels of the drawn keyboard lie in the box of `sel`: a picture of the board alone, on nothing. Its shadow does not count. */
export async function boardIn(p, sel) {
  await p.ev(`(() => { const s = document.createElement('style'); s.id = 'board-only'; s.textContent = 'html, body { background: none !important } body * { visibility: hidden !important } #board, #board * { visibility: visible !important }'; document.head.append(s); return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))); })()`);
  await p.send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
  const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png' });
  await p.send('Emulation.setDefaultBackgroundColorOverride');
  await p.ev(`document.querySelector('#board-only').remove()`);
  return p.ev(`(async () => {
    const img = new Image();
    img.src = 'data:image/png;base64,${data}';
    await img.decode();
    const c = new OffscreenCanvas(img.width, img.height);
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const solid = (x, y, w, h) => { let n = 0; const px = g.getImageData(x, y, Math.max(1, w), Math.max(1, h)).data; for (let i = 3; i < px.length; i += 4) if (px[i] > 240) n++; return n; };
    const b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();
    return { inside: solid(b.x, b.y, b.width, b.height), all: solid(0, 0, img.width, img.height) };
  })()`);
}

export async function boardChecks() {
  await scenario('home reduced motion', async () => {
    const h = await openPage(`${base}index.html`, { reduced: true });
    h.name = 'home (reduced motion)';
    await h.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
    await h.settled();
    check('home (reduced motion): the pause button starts pressed', await h.ev(`document.querySelector('#motion-toggle').getAttribute('aria-pressed') === 'true'`));
    // a busy machine draws its last still picture late: nothing is compared before 600 ms without a new one
    await h.waitFor('the last picture', `(() => { const now = __site.render + '/' + document.querySelector('#ground-canvas').dataset.frames; if (window.__seen !== now) { window.__seen = now; window.__since = performance.now(); } return performance.now() - window.__since >= 600; })()`).catch(() => {});
    const [h0, hg0] = [await h.stats(), await ground(h)];
    await sleep(600);
    const [h1, hg1] = [await h.stats(), await ground(h)];
    check('home (reduced motion): the ground and the boards are still pictures', hg0.state === 'live' && hg1.frames === hg0.frames && h1.render === h0.render && h0.heroLit > 0, `${h1.render - h0.render} renders and ${hg1.frames - hg0.frames} ground frames in 600 ms, ${JSON.stringify({ ...hg0, lit: h0.heroLit })}`);
    await h.go('effects');
    check('home (reduced motion): the effects board shows its effect on arrival', await h.reaches('the lit board', effectLit('ripple'), 5000));
    await h.ev(`document.querySelector('input[name="effect"][value="fade"]').click()`);
    check('home (reduced motion): an effect picked on a still board shows', await h.reaches('the lit board', effectLit('fade'), 5000));
    // the effects beside the basics: all of them in one list, each in its own colours; a basic gives the list back
    const { effects } = JSON.parse(fs.readFileSync(path.join(siteDir, 'gen/effects.json'), 'utf8'));
    const { id } = effects.find((e) => e.role === 'base');
    await h.waitFor('the list', `!document.querySelector('#effects-more').hidden`);
    check('effects: the list offers every effect beside the basics', (await h.ev(`document.querySelectorAll('#effects-more [role=option]').length`)) === effects.length);
    await h.ev(`document.querySelector('#effects-more .lb__opt[data-id="${id}"]').click()`);
    check('effects: an effect of the list plays in its own colours', await h.reaches('the lit board', effectLit(id), 5000) && await h.ev(`document.querySelector('input[name="set"]:checked').value === 'own' && !document.querySelector('input[name="effect"]:checked')`));
    await h.ev(`document.querySelector('input[name="effect"][value="wave"]').click()`);
    check('effects: a basic takes the board back from the list', await h.reaches('the lit board', effectLit('wave'), 5000) && await h.ev(`document.querySelector('input[name="set"]:checked').value !== 'own' && document.querySelector('#effects-more .lb__btn').dataset.value === ''`));
    const typed = await untouched(h);
    check('effects (reduced motion): the page types no key by itself', typed === 0, `${typed} presses`);
    none(h);
    await h.close();
  });

  await scenario('home', async () => {
    const p = await openPage(`${base}index.html`);
    p.name = 'home';
    await p.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
    await p.waitFor('frames', '__site.render > 30');
    await backgroundOk(p, 'home');
    // one button stops everything that moves by itself: the boards and the ground
    check('home: the pause button starts unpressed', (await p.ev(pressedPause)) === 'false');
    await p.ready(); // no page is prepared behind the counts below
    await p.ev(`document.querySelector('#motion-toggle').click()`);
    await p.settled();
    const still = await p.stats();
    const groundStill = await ground(p);
    await sleep(700);
    check('home: pause stops the boards and the ground', (await p.ev(pressedPause)) === 'true' && (await p.stats()).render === still.render && (await ground(p)).frames === groundStill.frames, `${(await p.stats()).render - still.render} renders`);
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
    await p.key('KeyG', 'g', false);
    await p.release('KeyG', 'g', 2);
    check('home: a key released while Ctrl is held is let go', await p.reaches('the release', '__site.held === 0', 3000), `held ${(await p.stats()).held}`);

    // every page's board draws while the page is shown, and the page before gives its previews back
    const silent = [];
    let most = 0;
    let mostLive = 0;
    for (const { id } of PAGES) {
      await p.go(id);
      if (id === 'install') {
        // this one has no light until the visitor agrees to the download
        await p.ev(`document.querySelector('#install-agree').click()`);
        check('install: agreeing to the download lights the keyboard', await p.reaches('the lit board', `__site.lastLit > 0 && /fetched/i.test(document.querySelector('#install-status').textContent)`));
      }
      const from = await p.ev(`__site.render`);
      if (!(await p.reaches(id, `__site.render > ${from + 3}`, 12000))) silent.push(id);
      const now = await p.stats();
      most = Math.max(most, now.contexts);
      if (id !== 'presets') mostLive = Math.max(mostLive, now.live);
    }
    check('pages: the board of every page draws', silent.length === 0, silent.join(', '));
    check('pages: at most 4 live WebGL contexts on every page', most <= 4, `${most}`);
    check('pages: previews stay few on every page', mostLive <= 5, `live ${mostLive}`);

    // pause and play make the sheets of the layers page anew: the ones before must be freed
    await p.go('layers');
    await p.waitFor('the sheets', `__site.litOf('"name":"wave"').length > 0`);
    await p.settled();
    const before = (await p.stats()).live;
    for (let i = 0; i < 6; i++) {
      const from = (await p.stats()).render;
      await p.ev(`document.querySelector('#motion-toggle').click()`);
      await p.waitFor('a frame', `__site.render > ${from}`);
    }
    check('layers: three pauses and plays leave no preview behind', (await p.stats()).live <= before + 1, `${before} -> ${(await p.stats()).live} live previews`);

    await p.go('tray');
    await p.ev(`document.querySelector('#tray-toggle').click()`);
    check('tray: the app window has its keys', await p.ev(`(() => { const k = [...document.querySelectorAll('#window-keys i')]; return k.length === 75 && k.every((i) => i.offsetWidth > 0 && i.offsetHeight > 0); })()`), `${await p.ev(`document.querySelectorAll('#window-keys i').length`)} keys`);

    // the site names no vendor but in what comes from data: the answer built from the provider catalog, the boards and the library
    await p.waitFor('the vendors', `document.querySelector('#vendors').textContent.length > 0`);
    const text = await p.ev(`(() => { const c = document.documentElement.cloneNode(true); c.querySelectorAll('#vendors, #pr-lb, #pr-grid').forEach((n) => n.remove()); c.querySelectorAll('script, style').forEach((n) => n.remove()); return c.textContent + [...c.querySelectorAll('[aria-label], [alt], meta[content]')].map((n) => n.getAttribute('aria-label') || n.getAttribute('alt') || n.getAttribute('content')).join(' '); })()`);
    check('pages: no vendor name outside the data-driven answer', !/wooting/i.test(text), (text.match(/.{0,30}wooting.{0,30}/i) || [''])[0]);
    const brands = JSON.parse(fs.readFileSync(path.join(siteDir, 'gen/brands.json'), 'utf8')).brands.map((b) => b.name);
    check('questions: the vendor answer comes from the list of brands', await p.ev(`document.querySelector('#vendors').textContent`) === `Supported now: ${brands.join(', ')}.`);
    none(p);
    await p.close();
  });

  await scenario('effects types by itself', async () => {
    const p = await openPage(`${base}index.html`);
    p.name = 'effects (types by itself)';
    await p.ready(); // the other pages press keys too while they are prepared
    await p.settled();
    const pressesFrom = async () => (await p.stats()).press;
    await p.go('effects');
    let from = await pressesFrom();
    check('effects: the board lights up by itself', await p.reaches('a lit board', `__site.press > ${from} && ${effectLit('ripple')}`), JSON.stringify(await p.stats()));
    await p.ev(`document.querySelector('input[name="effect"][value="fade"]').click()`);
    check('effects: the board lights up by itself after a change of effect', await p.reaches('a lit board', effectLit('fade')), JSON.stringify(await p.stats()));

    // the visitor holds L, the first key the page types: the page waits, then types on around it
    await p.key('KeyL', 'l', false);
    const r = await p.ev(`new Promise((res) => {
      const mine = __site.heldKeys[0];
      const presses = __site.press;
      const start = performance.now();
      let rest = 0;
      let lost = __site.heldKeys.length !== 1;
      const look = () => {
        const ms = performance.now() - start;
        if (!__site.heldKeys.includes(mine)) lost = true;
        if (!rest && __site.press > presses) rest = ms;
        if (__site.press >= presses + 6 || ms > 40000) res({ lost, rest, typed: __site.press - presses });
        else setTimeout(look, 0);
      };
      look();
    })`);
    check('effects: the page stops typing at a key of the visitor\'s, and goes on after about 8 s', r.rest > 7500 && r.typed >= 6, JSON.stringify(r));
    check('effects: a key the visitor holds stays down while the page types', !r.lost, JSON.stringify(r));
    await p.release('KeyL', 'l', 0);

    // pausing puts the clock on the still picture: the visitor's key of before must not hold the page back after it
    await p.ev(`document.querySelector('#motion-toggle').click()`);
    const paused = await untouched(p);
    check('effects: the page types nothing while it is paused', paused === 0 && (await p.stats()).held === 0, `${paused} presses, held ${(await p.stats()).held}`);
    from = await pressesFrom();
    await p.ev(`document.querySelector('#motion-toggle').click()`);
    check('effects: the page types again after a pause', await p.reaches('a press', `__site.press > ${from}`, 6000));

    await p.go('questions');
    const left = await untouched(p);
    check('effects: the page types nothing once it is left', left === 0 && (await p.stats()).held === 0, `${left} presses, held ${(await p.stats()).held}`);

    // a question chosen there types its word; leaving in the middle of it lets go of the keys
    from = await pressesFrom();
    await p.clickAt('.faq details:nth-of-type(2) summary');
    check('questions: the board types the word of the chosen answer', await p.reaches('a press', `__site.press > ${from}`, 5000));
    await p.go('install');
    const after = await untouched(p);
    check('questions: the page types nothing once it is left', after === 0 && (await p.stats()).held === 0, `${after} presses, held ${(await p.stats()).held}`);
    none(p);
    await p.close();
  });

  for (const [board, before] of [['', ''], [', flat board', NO_WEBGL]]) {
    await scenario(`questions${board}`, async () => {
      const p = await openPage(`${base}questions.html`, { reduced: true, viewport: [1280, 720], before }); // reduced motion: the board stands where it belongs at once
      p.name = `questions${board}`;
      await p.ready();
      for (const size of [[1280, 720], [2400, 1270]]) {
        await p.resize(...size);
        const wrong = [];
        const count = await p.ev(`document.querySelectorAll('.faq details').length`);
        for (let n = 1; n <= count; n++) {
          const item = `.faq details:nth-of-type(${n})`;
          if (!(await p.ev(`document.querySelector('${item}').open`))) await p.clickAt(`${item} summary`);
          await p.waitFor('the answer', `document.querySelector('${item}').open`);
          await p.settled();
          const { inside, all } = await boardIn(p, `${item} > div`);
          const scrolls = await p.ev(`document.documentElement.scrollHeight > innerHeight || document.documentElement.scrollWidth > innerWidth`);
          if (inside || !all || scrolls) wrong.push(`question ${n}: ${inside} of the board's ${all} pixels in the answer${scrolls ? ', the page scrolls' : ''}`);
        }
        check(`questions${board}: no answer touches the board and nothing scrolls at ${size.join('x')}`, count > 0 && wrong.length === 0, wrong.join('; '));
      }
      if (!board) {
        await p.ev(`document.querySelector('.faq details[open] summary').focus()`);
        await p.named('ArrowDown');
        check('questions: an arrow key goes on to the next question and opens it', await p.reaches('the first question', `document.querySelector('.faq details[open] summary') === document.activeElement && document.querySelector('.faq details').open`, 3000));
      }
      none(p);
      await p.close();
    });
  }

  await scenario('keys after a page change', async () => {
    const p = await openPage(`${base}index.html`, { before: NEVER_SEEN_AGAIN });
    p.name = 'pages (keys after a change)';
    const boardThere = `!document.querySelector('#board').hidden`;
    await p.waitFor('the keyboard playing', `${boardThere} && __site.render > 30`);
    await p.ev('window.__holdSeen = true, window.__boardGone = false'); // it was reported gone while it was still being made
    await p.go('presets'); // the large keyboard goes into the line of small ones and is put away
    await p.waitFor('the keyboard reported gone', 'window.__boardGone', 60000); // the page may still be in the making
    await p.go('share');
    await p.waitFor('the keyboard back', boardThere);
    await p.key('KeyG', 'g', false);
    check('pages: the large keyboard hears a key before the browser has said it is on the screen again', await p.reaches('the key held', '__site.held > 0', 3000), `held ${(await p.stats()).held}`);
    await p.key('KeyG', 'g');
    none(p);
    await p.close();
  });

  await scenario('lost for good', async () => {
    const before = KEEP_BOARD;
    const p = await openPage(`${base}tray.html`, { before });
    p.name = 'tray (context lost for good)';
    await p.waitFor('the board', `window.__board && __site.render > 3`);
    await p.ev(`window.__board.getExtension('WEBGL_lose_context').loseContext()`);
    const inSlot = `(() => { const [a, b] = ['#board', '#tray .slot'].map((s) => document.querySelector(s).getBoundingClientRect()); return !!document.querySelector('#board [data-flat]') && ['left', 'top', 'width', 'height'].every((k) => Math.abs(a[k] - b[k]) < 2); })()`;
    check('pages: a context lost for good leaves a flat board in the place the page keeps for it', await p.reaches('the flat board', inSlot, 15000));
    none(p);
    await p.close();
  });

  await scenario('lost under the sheets', async () => {
    const p = await openPage(`${base}layers.html`, { before: KEEP_BOARD });
    p.name = 'layers (context lost for good)';
    await p.waitFor('the sheets', `window.__board && __site.litOf('"name":"wave"').length > 0`);
    await p.ev(`window.__board.getExtension('WEBGL_lose_context').loseContext()`);
    await p.waitFor('the flat board', `!!document.querySelector('#board [data-flat]')`, 15000);
    await p.go('tray');
    check('layers: left with a flat board, the sheets give their previews back', await p.reaches('the previews given back', `__site.create - __site.destroy <= 1`, 10000), JSON.stringify(await p.stats()));
    none(p);
    await p.close();
  });

  await scenario('no WebGL', async () => {
    const p = await openPage(`${base}index.html`, { before: NO_WEBGL });
    p.name = 'pages (no WebGL)';
    // the other pages are not waited for: a page is made at the latest when it is asked for
    await p.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
    const silent = [];
    for (const id of ['home', 'effects', 'presets', 'layers']) {
      if (id !== 'home') await p.go(id);
      const from = await p.ev(`__site.render`);
      if (!(await p.reaches(id, `__site.render > ${from + 3}`, 8000))) silent.push(id);
    }
    check('pages (no WebGL): flat boards play in place of the solid ones', silent.length === 0, silent.join(', '));
    check('pages (no WebGL): the ground is the still one', await p.ev(`document.documentElement.dataset.ground === 'css'`));
    none(p);
    await p.close();
  });
}
