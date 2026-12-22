// What arrives late or not at all: a page asked for before it is made, a file that fails, a choice made while the engine is
// on its way, a place in a page left in a hurry, and an old link typed on the open home page.

import { base, check, entries, openPage, scenario, sleep } from './harness.mjs';

const go = (id) => `document.querySelector('[data-nav="${id}"]').click()`;
const onPage = (id) => `document.documentElement.dataset.page === '${id}'`;
const at = (y) => `Math.abs(scrollY - ${y}) < 3`;
// not to the pixel: cards above that draw for the first time grow a little, and the browser holds the view still
const written = (y) => `Math.abs(history.state?.scroll - ${y}) < 3`;
const HERO = `document.querySelector('#hero-now').textContent !== ''`;
const BOARD_GONE = `document.querySelector('#board').hidden`;
const SAYS_FAILED = `document.querySelector('#pr-loading').textContent.includes('could not be loaded')`;
const GRID = `document.querySelectorAll('.pcard').length > 0 && !document.querySelector('#pr-tool').hidden && document.querySelector('#pr-loading').hidden`;
// the effects board is told by the name of its layer, a sheet of the layers page by the name of its file
const sheets = (name) => `__site.litOf('"name":"${name}"').length`;
const previews = (name) => `__site.litOf('"layers":[{"name":"${name}"').length`;
const sound = (p) => check(`${p.name}: no uncaught exception`, !p.problems.some((x) => x.startsWith('exception')), p.problems.join(' | '));
const ends = (path) => (url) => url.endsWith(path);

export async function faultChecks() {
  await scenario('faults: a page asked for early', async () => {
    let late = true;
    const p = await openPage(`${base}layers.html`, { hold: (url) => late && ends('/js/pages/presets.js')(url) });
    p.name = 'faults (page asked for early)';
    await p.waitFor('the sheets', `__site.render > 10 && !${BOARD_GONE}`);
    await p.ev(go('presets'));
    check('faults: a page asked for before it is made puts the board before to rest', await p.reaches('the board at rest', `${BOARD_GONE} && __site.create === __site.destroy`), JSON.stringify(await p.stats()));
    late = false;
    await p.unhold();
    check('faults: the late page then arrives', await p.reaches('the grid', GRID, 30000));
    sound(p);
    await p.close();
  });

  await scenario('faults: the line of boards on its way', async () => {
    const p = await openPage(`${base}questions.html`, { hold: (url) => /\/(gen\/presets|samples)\/(profile|effect)\//.test(url) });
    p.name = 'faults (slow line of boards)';
    const board = () => p.waitFor('the board', `__site.render > 10 && !${BOARD_GONE}`);
    await board();
    // once to have the page made (its files held, the line never comes), then again from a board that plays
    await p.ev(go('presets'));
    await p.waitFor('the grid', `window.__presets?.trail.includes('shown')`, 40000);
    await p.go('questions');
    await board();
    await p.ev(go('presets'));
    check('faults: the board before rests while the line of boards is still on its way', await p.reaches('the board at rest', BOARD_GONE), JSON.stringify(await p.stats()));
    sound(p);
    await p.close();
  });

  await scenario('faults: a script that fails', async () => {
    for (const [file, what] of [['/js/pages/presets.js', 'the script of the presets page'], ['/js/pages/home.js', 'a module the site starts with']]) {
      const p = await openPage(`${base}presets.html`, { fail: ends(file) });
      p.name = `faults (${file})`;
      check(`faults: when ${what} fails, the presets say so`, await p.reaches('the message', SAYS_FAILED, 20000), await p.ev(`document.querySelector('#pr-loading').textContent`));
      await p.close();
    }
  });

  await scenario('faults: a file of the presets fails', async () => {
    let down = true;
    const p = await openPage(`${base}index.html`, { fail: (url) => down && ends('/gen/layouts/generic/ansi-full.json')(url) });
    p.name = 'faults (presets file)';
    await p.waitFor('the hero label', HERO);
    await p.ev(go('presets'));
    check('faults: presets that cannot load say so', await p.reaches('the message', SAYS_FAILED, 20000));
    down = false;
    await p.go('home');
    await p.ev(go('presets'));
    check('faults: and load on the next visit', await p.reaches('the grid', GRID, 30000), await p.ev(`document.querySelector('#pr-loading').textContent`));
    sound(p);
    await p.close();
  });

  await scenario('faults: the large keyboard fails', async () => {
    let down = true;
    const fail = (url) => down && ends('/gen/layouts/generic/ansi-75.json')(url);
    const q = await openPage(`${base}presets.html#${entries[0].id}`, { fail });
    q.name = 'faults (detail without keyboard)';
    check('faults: without the large keyboard the detail still gives the facts and the file', await q.reaches('the file', `!document.querySelector('#pr-download').hidden && document.querySelectorAll('#pr-layers li').length > 0 && !document.querySelector('#pr-error').hidden`, 30000));
    sound(q);
    await q.close();

    const p = await openPage(`${base}tray.html`, { fail });
    p.name = 'faults (large keyboard)';
    await p.ready();
    down = false;
    await p.go('home');
    await p.go('tray');
    check('faults: a large keyboard that failed to load is there on the next visit', await p.reaches('the board', `!${BOARD_GONE} && __site.create > __site.destroy`, 20000), JSON.stringify(await p.stats()));
    sound(p);
    await p.close();
  });

  await scenario('faults: choices while the engine loads', async () => {
    let late = true;
    const hold = (url) => late && ends('/gen/effects.wasm')(url);
    const p = await openPage(`${base}effects.html`, { hold });
    p.name = 'faults (early effect)';
    await p.waitFor('the form', `document.readyState !== 'loading' && !!document.querySelector('input[name="effect"][value="wave"]')`);
    await p.ev(`document.querySelector('input[name="effect"][value="wave"]').click()`);
    late = false;
    await p.unhold();
    const wave = await p.reaches('a board', '__site.create > 0', 20000) && await p.ev(`${previews('wave')} > 0 && ${previews('ripple')} === 0`);
    check('faults: an effect picked while the engine loads is the one that plays', wave);
    sound(p);
    await p.close();

    late = true;
    const q = await openPage(`${base}layers.html`, { hold });
    q.name = 'faults (early layer)';
    await q.waitFor('the rows', `document.readyState !== 'loading' && !!document.querySelector('[data-layer="wave"] [role="switch"]')`);
    await q.ev(`document.querySelector('[data-layer="wave"] [role="switch"]').click()`);
    late = false;
    await q.unhold();
    const off = await q.reaches('the sheets', `__site.render > 5 && ${sheets('ripple')} > 0`, 20000)
      && await q.ev(`document.querySelector('[data-layer="wave"]').hasAttribute('data-off') && document.querySelector('[data-layer="wave"] [type="range"]').disabled && ${sheets('wave')} === 0`);
    check('faults: a layer switched off while the engine loads stays off', off);
    sound(q);
    await q.close();
  });

  await scenario('faults: places in a page', async () => {
    let late = false;
    const p = await openPage(`${base}index.html`, { viewport: [1280, 720], hold: (url) => late && ends('/js/pages/presets.js')(url) });
    p.name = 'faults (places)';
    await p.ready();
    await p.go('presets');
    await p.waitFor('the grid', 'document.documentElement.scrollHeight > 3000');
    // Back in the frame of the scroll, before the place is written to the history
    await p.ev(`(async () => { scrollTo({ top: 1500, behavior: 'instant' }); await new Promise((r) => requestAnimationFrame(r)); history.back(); })()`);
    await p.waitFor('home', onPage('home'));
    await p.ev('history.forward()');
    check('faults: Back right after a scroll, and Forward, keep the place', await p.reaches('the place', `${onPage('presets')} && ${at(1500)}`), `${await p.ev('scrollY')}`);
    // a reload, and Forward to the page before it is made
    await p.ev(`scrollTo({ top: 1400, behavior: 'instant' })`);
    await p.waitFor('the place written down', written(1400));
    await p.ev('history.back()');
    await p.waitFor('home', onPage('home'));
    late = true;
    await p.ev('window.__old = true');
    await p.send('Page.reload');
    await p.waitFor('home again', `window.__old === undefined && ${HERO}`, 30000);
    await p.ev('history.forward()');
    await p.waitFor('the presets', onPage('presets'));
    late = false;
    await p.unhold();
    check('faults: Forward to a page not made yet takes its place once it stands', await p.reaches('the place', `${GRID} && ${at(1400)}`, 30000), `${await p.ev('scrollY')}`);
    sound(p);
    await p.close();
  });

  // The other order: the preload has asked for the page before the visitor does, and so it makes it first.
  await scenario('faults: places in a page the preload asks for', async () => {
    let late = false;
    let down = false;
    const isPresets = ends('/js/pages/presets.js');
    const p = await openPage(`${base}index.html`, { viewport: [1280, 720], hold: (url) => late && isPresets(url), fail: (url) => down && isPresets(url) });
    p.name = 'faults (places, preload first)';
    await p.ready();
    await p.go('presets');
    await p.waitFor('the grid', 'document.documentElement.scrollHeight > 3000');
    // leaves the presets at `y` and loads home anew; returns when the preload has asked for the presets (held, or failed)
    const leaveAndReload = async (y = 1400, how = () => { late = true; }) => {
      await p.ev(`scrollTo({ top: ${y}, behavior: 'instant' })`);
      await p.waitFor('the place written down', written(y));
      await p.ev('history.back()');
      await p.waitFor('home', onPage('home'));
      how();
      const seen = p.requests.length;
      await p.ev('window.__old = true');
      await p.send('Page.reload');
      await p.waitFor('home again', `window.__old === undefined && ${HERO}`, 30000);
      for (const end = Date.now() + 30000; !p.requests.slice(seen).some(isPresets); await sleep(50)) {
        if (Date.now() > end) throw new Error('the preload never asked for the presets');
      }
    };
    const forward = async () => {
      await p.ev('history.forward()');
      await p.waitFor('the presets', onPage('presets'));
    };
    const arrives = async () => {
      late = false;
      await p.unhold();
      await p.waitFor('the grid', GRID, 30000);
    };
    const place = async (y) => p.reaches('the place', at(y), 3000);

    await leaveAndReload();
    await forward();
    await arrives();
    check('faults: Forward to a page the preload has asked for takes its place once it stands', await place(1400), `${await p.ev('scrollY')}`);

    await leaveAndReload();
    await forward();
    await p.ev('history.back()');
    await p.waitFor('home', onPage('home'));
    await forward();
    await arrives();
    check('faults: Back before the page stands, and Forward, keep its place', await place(1400), `${await p.ev('scrollY')}`);

    await leaveAndReload();
    await forward();
    const landed = await p.ev('scrollY');
    await p.ev(`scrollTo({ top: 0, behavior: 'instant' })`);
    await arrives();
    check('faults: a visitor who scrolls before the page stands is not thrown back', landed > 0 && await p.ev(at(0)), `from ${landed} to ${await p.ev('scrollY')}`);

    // A place with the foot of the unmade page on screen: the browser must not follow it down as the grid grows above. It
    // would once the page left behind and the board are gone from the screen: until then the browser holds on to them.
    await leaveAndReload(600);
    await forward();
    await p.waitFor('the change over and the board at rest', `!document.querySelector('[data-leaving]') && ${BOARD_GONE}`);
    await arrives();
    check('faults: a place near the top is kept while the page grows below it', await place(600), `${await p.ev('scrollY')}`);

    await leaveAndReload(1400, () => { down = true; });
    await forward();
    check('faults: Forward to a page that fails shows the top, where it says so', await p.reaches('the message', `${SAYS_FAILED} && scrollY < 100`, 20000), `${await p.ev('scrollY')}`);
    sound(p);
    await p.close();
  });

  // the page that was loaded takes the place it was left at; an entry made after it does not
  await scenario('faults: a link to the first page before it is made', async () => {
    let late = false;
    const p = await openPage(`${base}presets.html`, { viewport: [1280, 720], hold: (url) => late && ends('/js/pages/presets.js')(url) });
    p.name = 'faults (first page)';
    await p.waitFor('the grid', `${GRID} && document.documentElement.scrollHeight > 3000`);
    await p.ev(`scrollTo({ top: 1400, behavior: 'instant' })`);
    await p.waitFor('the place written down', written(1400));
    late = true;
    await p.ev('window.__old = true');
    await p.send('Page.reload');
    // the site's script has run
    await p.waitFor('the page again', `window.__old === undefined && performance.getEntriesByType('navigation')[0].domContentLoadedEventEnd > 0`, 30000);
    await p.ev(go('home'));
    await p.ev(go('presets'));
    late = false;
    await p.unhold();
    await p.waitFor('the grid', GRID, 30000);
    check('faults: a link to a page not made yet starts at its top, also after a reload there', await p.ev(at(0)), `${await p.ev('scrollY')}`);
    sound(p);
    await p.close();
  });

  await scenario('faults: an old link on the open home page', async () => {
    const p = await openPage(`${base}index.html`);
    p.name = 'faults (old link)';
    await p.waitFor('the hero label', HERO);
    await p.ev(`location.hash = '#effects'`);
    check('faults: an old hash typed on the open home page leads to the page', await p.reaches('the effects', `location.pathname.endsWith('/effects.html') && ${onPage('effects')}`, 15000), await p.ev('location.href'));
    sound(p);
    await p.close();
  });
}
