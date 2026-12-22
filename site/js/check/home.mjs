// The home page: still under reduced motion, one pause button for all that moves, a board in every section, few previews
// and contexts at every height, and no vendor name of its own.

import fs from 'node:fs';
import path from 'node:path';
import { base, check, none, openPage, scenario, siteDir, sleep } from './harness.mjs';
import { backgroundOk, ground } from './ground.mjs';

// lit keys of the effects board: its layer is named after the effect, the layers section's sheets are capitalised
const effectLit = (type) => `__site.litOf('"layers":[{"name":"${type}"').some((n) => n > 0)`;
const show = (p, sel) => p.ev(`document.querySelector('${sel}').scrollIntoView({ block: 'center', behavior: 'instant' })`);

export async function homeChecks() {
  await scenario('home reduced motion', async () => {
    const h = await openPage(`${base}index.html`, { reduced: true });
    h.name = 'home (reduced motion)';
    await h.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
    await h.settled();
    check('home (reduced motion): the pause button starts pressed', await h.ev(`document.querySelector('#motion-toggle').getAttribute('aria-pressed') === 'true'`));
    const [h0, hg0] = [await h.stats(), await ground(h)];
    await sleep(600);
    check('home (reduced motion): the ground and the boards are still pictures', hg0.state === 'live' && (await ground(h)).frames === hg0.frames && (await h.stats()).render === h0.render && h0.heroLit > 0, JSON.stringify({ ...hg0, lit: h0.heroLit }));
    await show(h, '#effects-board');
    check('home (reduced motion): the effects board shows its effect on arrival', await h.reaches('the lit board', effectLit('ripple'), 5000));
    await h.ev(`document.querySelector('input[name="effect"][value="fade"]').click()`);
    check('home (reduced motion): an effect picked on a still board shows', await h.reaches('the lit board', effectLit('fade'), 5000));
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
    await p.key('KeyG', 'g', false);
    await p.release('KeyG', 'g', 2);
    check('home: a key released while Ctrl is held is let go', await p.reaches('the release', '__site.held === 0', 3000), `held ${(await p.stats()).held}`);

    // every section's board draws while it is on screen, and boards left behind give their context and preview back
    const silent = [];
    let most = 0;
    let mostLive = 0;
    for (const sel of ['#layers-board', '#effects-board', '#file-board', '#tray-board', '#install-board', '#close-board']) {
      await show(p, sel);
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

    // pause and play make the sheets of the layers section anew: the ones before must be freed
    await show(p, '#layers-board');
    await p.waitFor('the sheets', `__site.litOf('"name":"wave"').length > 0`);
    await p.settled();
    const before = (await p.stats()).live;
    for (let i = 0; i < 6; i++) {
      const from = (await p.stats()).render;
      await p.ev(`document.querySelector('#motion-toggle').click()`);
      await p.waitFor('a frame', `__site.render > ${from}`);
    }
    check('home: three pauses and plays leave no preview behind', (await p.stats()).live <= before + 1, `${before} -> ${(await p.stats()).live} live previews`);

    await p.ev(`document.querySelector('#tray-toggle').click()`);
    check('home: the app window has its keys', await p.ev(`(() => { const k = [...document.querySelectorAll('#window-keys i')]; return k.length === 75 && k.every((i) => i.offsetWidth > 0 && i.offsetHeight > 0); })()`), `${await p.ev(`document.querySelectorAll('#window-keys i').length`)} keys`);

    // the page names no vendor but in the answer built from the provider catalog
    await p.waitFor('the vendors', `document.querySelector('#vendors').textContent.length > 0`);
    const text = await p.ev(`(() => { const c = document.documentElement.cloneNode(true); c.querySelector('#vendors').remove(); c.querySelectorAll('script, style').forEach((n) => n.remove()); return c.textContent + [...c.querySelectorAll('[aria-label], [alt], meta[content]')].map((n) => n.getAttribute('aria-label') || n.getAttribute('alt') || n.getAttribute('content')).join(' '); })()`);
    check('home: no vendor name outside the data-driven answer', !/wooting/i.test(text), (text.match(/.{0,30}wooting.{0,30}/i) || [''])[0]);
    check('home: the vendor answer comes from the catalog', /wooting/i.test(await p.ev(`document.querySelector('#vendors').textContent`)) === /wooting/i.test(fs.readFileSync(path.join(siteDir, 'gen/catalog.json'), 'utf8')));
    none(p);
    await p.close();
  });

  // a tall screen holds more sections at once: the context limit is closest there
  await scenario('home tall screen', async () => {
    const p = await openPage(`${base}index.html`, { viewport: [1080, 1920] });
    p.name = 'home (1080x1920)';
    await p.waitFor('the hero label', `document.querySelector('#hero-now').textContent !== ''`);
    await p.settled();
    let most = 0;
    const height = await p.ev('document.documentElement.scrollHeight - innerHeight');
    for (let y = 0; y < height + 640; y += 640) {
      // two frames and a moment: the observers have reported, boards are made and dropped
      most = Math.max(most, await p.ev(`new Promise((res) => { scrollTo({ top: ${y}, behavior: 'instant' }); requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(() => res(__site.contexts()), 100))); })`));
    }
    check('home (1080x1920): at most 4 live WebGL contexts at every height', most >= 1 && most <= 4, `${most}`);
    none(p);
    await p.close();
  });
}
