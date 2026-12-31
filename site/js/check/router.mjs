// The pages as addresses: each file opens on its own page, a click changes the page without a document load, Back, Forward,
// a refresh and the links from when the site was one long page work, every page fits its window, and nothing is left behind.

import fs from 'node:fs';
import path from 'node:path';
import { PAGES, base, check, entries, none, openPage, origin, scenario, siteDir, sleep } from './harness.mjs';

const VISIBLE = `[...document.querySelectorAll('.page')].filter((s) => !s.hidden).map((s) => s.id).join()`;
const DETAIL = `document.querySelector('#pr-dialog').open`;
/** What a visitor and a screen reader are told about where they are. */
const PLACE = `JSON.stringify({ visible: ${VISIBLE}, title: document.title, path: location.pathname.split('/').pop(), marked: [...document.querySelectorAll('.nav__links [aria-current=page]')].map((a) => a.dataset.nav).join(), focus: document.activeElement?.closest('.page') && document.activeElement.tagName })`;

const read = (file) => fs.readFileSync(path.join(siteDir, file), 'utf8');
const attribute = (html, pattern) => (pattern.exec(html) || [])[1] ?? '';
const titles = new Map();

// What a browser without JavaScript, a search engine and a shared link see: the file alone.
function fileChecks() {
  const heads = PAGES.map(({ id, file }) => {
    const html = read(file);
    const shown = [...html.matchAll(/<section class="page[^>]* id="[^>]*>/g)].map((m) => m[0]).filter((tag) => !/\shidden[\s>]/.test(tag)).map((tag) => attribute(tag, / id="([^"]+)"/));
    const address = `https://noxloveya.github.io/lampkey/${id === 'home' ? '' : file}`;
    const head = { title: attribute(html, /<title>([^<]+)</), description: attribute(html, /<meta name="description" content="([^"]+)"/) };
    titles.set(id, head.title);
    const right = shown.join() === id && head.title && head.description && !html.includes('{{')
      && html.includes(`<link rel="canonical" href="${address}">`) && html.includes(`<meta property="og:url" content="${address}">`)
      && html.includes(`<meta property="og:title" content="${head.title}">`) && html.includes(`<meta property="og:description" content="${head.description}">`);
    check(`${file}: the file shows its own page under its own title, description and address`, right, JSON.stringify({ shown, address, ...head }));
    return head;
  });
  check('pages: no two share a title or a description', new Set(heads.map((h) => h.title)).size === PAGES.length && new Set(heads.map((h) => h.description)).size === PAGES.length);
}

const placeOf = (id, focus) => JSON.stringify({ visible: id, title: titles.get(id), path: id === 'home' ? '' : `${id}.html`, marked: id === 'home' ? '' : id, focus });

export async function routerChecks() {
  fileChecks();

  await scenario('addresses', async () => {
    const p = await openPage(`${base}index.html`);
    p.name = 'addresses';
    const open = async (address) => {
      await p.ev('window.__old = true');
      await p.send('Page.navigate', { url: `${base}${address}` });
      await p.waitFor(address, `window.__old === undefined && document.readyState !== 'loading' && document.querySelectorAll('.page').length > 0`);
    };
    const wrong = [];
    for (const { id, file } of PAGES) {
      await open(file);
      const seen = JSON.parse(await p.ev(PLACE));
      if (seen.visible !== id || seen.title !== titles.get(id) || seen.marked !== (id === 'home' ? '' : id)) wrong.push(`${file}: ${JSON.stringify(seen)}`);
    }
    check('pages: every address opens on its own page', wrong.length === 0, wrong.join('; '));
    const lost = [];
    for (const [hash, to] of [['layers', 'layers'], ['effects', 'effects'], ['file', 'share'], ['tray', 'tray'], ['install', 'install'], ['questions', 'questions']]) {
      await p.ev('window.__old = true');
      await p.send('Page.navigate', { url: `${base}index.html?${hash}#${hash}` }); // the query makes it a load, as a link from outside is
      if (!(await p.reaches(hash, `location.pathname.endsWith('/${to}.html') && ${VISIBLE} === '${to}'`, 15000))) lost.push(`#${hash}: ${await p.ev('location.href')}`);
    }
    check('pages: the links of the one long page lead to the pages of today', lost.length === 0, lost.join('; '));
    none(p);
    await p.close();
  });

  await scenario('page changes', async () => {
    const p = await openPage(`${base}index.html`, { viewport: [1280, 720] });
    p.name = 'page changes';
    await p.ready();
    // the most of each at any frame, the changes included
    await p.ev(`(() => { window.__same = true; const most = window.__most = { contexts: 0, cards: 0 }; const look = () => { most.contexts = Math.max(most.contexts, __site.contexts()); most.cards = Math.max(most.cards, document.querySelectorAll('.pcard[data-live]').length); requestAnimationFrame(look); }; look(); })()`);
    const asked = p.requests.length;

    const wrong = [];
    const scrolls = [];
    const fits = async (id) => {
      const over = await p.ev(`[document.documentElement.scrollHeight - innerHeight, document.documentElement.scrollWidth - innerWidth]`);
      if ((id !== 'presets' && over[0] > 0) || over[1] > 0) scrolls.push(`${id} at ${await p.ev('innerWidth')}: ${over}`);
    };
    for (const { id } of [...PAGES.slice(1), PAGES[0]]) {
      await p.clickAt(`[data-nav="${id}"]`);
      if (!(await p.reaches(id, `${PLACE} === ${JSON.stringify(placeOf(id, 'H1'))} && !document.querySelector('[data-leaving]')`, 10000))) wrong.push(`${id}: ${await p.ev(PLACE)}`);
      await fits(id);
      await p.resize(2000, 1100);
      await fits(id);
      await p.resize(1280, 720);
    }
    check('pages: a click in the navigation shows the page, with its address, title and mark, and the focus on its heading', wrong.length === 0, wrong.join('; '));
    check('pages: nothing scrolls at 1280x720 and 2000x1100 but the presets, and nothing sideways', scrolls.length === 0, scrolls.join('; '));

    // a held key does not stay down on a page that is gone
    await p.key('KeyG', 'g', false);
    await p.waitFor('the key held', '__site.held > 0');
    await p.ev(`document.querySelector('[data-nav="share"]').click()`);
    check('pages: a change of page lets go of the held keys', await p.reaches('the release', '__site.held === 0', 3000), `held ${(await p.stats()).held}`);
    await p.key('KeyG', 'g');

    // clicks faster than the changes: the last one counts
    await p.ev(`(async () => { for (const id of ${JSON.stringify([...PAGES.map((q) => q.id), 'effects', 'home', 'presets', 'tray'])}) { document.querySelector(\`[data-nav="\${id}"]\`).click(); await new Promise((r) => setTimeout(r, 40)); } })()`);
    check('pages: quick clicks through all of them end on the last one, alone', await p.reaches('the last page', `${PLACE} === ${JSON.stringify(placeOf('tray', 'H1'))} && !document.querySelector('[data-leaving]') && document.getAnimations().every((a) => !a.effect?.target?.closest?.('.page[hidden]'))`, 5000), await p.ev(PLACE));

    // Back and Forward, the place in the presets and the detail's own entry
    await p.go('home');
    await p.go('presets');
    await p.ev(`scrollTo({ top: 900, behavior: 'instant' })`);
    await p.go('questions');
    check('pages: a new page starts at its top', (await p.ev('scrollY')) === 0);
    const at = (id) => `${VISIBLE} === '${id}' && document.title === ${JSON.stringify(titles.get(id))}`;
    await p.ev('history.back()');
    check('pages: Back shows the page before, where the visitor left it', await p.reaches('the presets', `${at('presets')} && Math.abs(scrollY - 900) < 3`, 5000), await p.ev(`${PLACE} + scrollY`));
    await p.ev('history.forward()');
    check('pages: Forward shows the next one again', await p.reaches('the questions', at('questions'), 5000), await p.ev(PLACE));
    await p.go('presets');
    const { id: first, name } = entries[0];
    await p.ev(`document.querySelector('.pcard[data-id="${first}"] .pcard__btn').click()`);
    await p.waitFor('the detail', `${DETAIL} && document.querySelector('#pr-name').textContent === ${JSON.stringify(name)}`);
    await p.ev('history.back()');
    const closed = await p.reaches('the grid', `!${DETAIL} && ${at('presets')} && location.hash === ''`, 5000);
    await p.ev('history.back()');
    check('pages: Back in the detail closes it, and Back again leaves the presets', closed && await p.reaches('the page before', at('questions'), 5000), await p.ev(PLACE));
    await p.ev('history.go(2)');
    check('pages: Forward over both opens the preset again', await p.reaches('the detail', `${VISIBLE} === 'presets' && ${DETAIL} && location.hash === '#${first}'`, 8000), await p.ev(PLACE));
    await p.ev('history.go(-2)');
    check('pages: leaving from an open detail closes it', await p.reaches('the questions', `${at('questions')} && !${DETAIL}`, 5000), await p.ev(PLACE));

    // clicks that are the browser's: a new tab
    const kept = await p.ev(`(() => { const link = document.querySelector('[data-nav="layers"]'); const taken = []; const stop = (e) => { taken.push(e.defaultPrevented); e.preventDefault(); }; addEventListener('click', stop); for (const how of [{ ctrlKey: true }, { shiftKey: true }, { metaKey: true }]) link.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...how })); removeEventListener('click', stop); return !taken.includes(true) && taken.length === 3 && ${VISIBLE} === 'questions'; })()`);
    check('pages: a click with a modifier key stays the browser\'s', kept);

    // round after round: what the pages hold must not grow
    const round = async () => {
      for (const { id } of PAGES) await p.go(id);
      await p.go('home');
      // At home one preview stays, the large keyboard's. The others are not all back at once: the sheets of the layers page
      // lie down over the frames after it is left (scene/stage.js), and a browser that is late with its frames holds them yet.
      await p.reaches('the previews given back', `__site.create - __site.destroy <= 1`, 20000);
      await p.settled();
      await p.send('HeapProfiler.collectGarbage');
      const { live, contexts } = await p.stats();
      const { result } = await p.send('Memory.getDOMCounters');
      return { live, contexts, listeners: result.jsEventListeners, nodes: result.nodes };
    };
    const one = await round();
    for (const { id } of PAGES) await p.go(id);
    const three = await round();
    check('pages: three rounds of all pages leave no preview, context, listener or element behind', one.live <= 1 && three.live <= 1 && three.contexts <= one.contexts && three.listeners <= one.listeners + 4 && three.nodes <= one.nodes + 40, `${JSON.stringify(one)} -> ${JSON.stringify(three)}`);
    const most = await p.ev('window.__most');
    check('pages: at most 4 WebGL contexts and 12 live cards at any moment', most.contexts <= 4 && most.cards <= 12, JSON.stringify(most));
    const again = p.requests.slice(asked).map((url) => url.slice(origin.length)).filter((url) => /\.(html|wasm|js|css)$|\/$|index\.json$/.test(url));
    check('pages: nothing of all this loads a document, a script, the engine or the preset index', (await p.ev('window.__same === true')) && again.length === 0, again.join(', '));

    // a refresh keeps the page
    await p.go('layers');
    await p.send('Page.reload');
    check('pages: a refresh opens the same page', await p.reaches('the page again', `window.__same === undefined && ${at('layers')} && location.pathname.endsWith('/layers.html')`, 15000), await p.ev(PLACE));
    none(p);
    await p.close();
  });

  await scenario('page changes reduced motion', async () => {
    const p = await openPage(`${base}layers.html`, { reduced: true });
    p.name = 'page changes (reduced motion)';
    await p.ready();
    const now = await p.ev(`(() => { document.querySelector('[data-nav="tray"]').click(); return ${VISIBLE} === 'tray' && !document.querySelector('[data-leaving]') && document.getAnimations().length === 0; })()`);
    check('pages (reduced motion): the page changes at once, without a movement', now, await p.ev(PLACE));
    const { frames } = await p.ev(`({ frames: __site.render })`);
    await sleep(500);
    check('pages (reduced motion): the board of the new page is a still picture', (await p.ev('__site.render')) <= frames + 2 && (await p.stats()).live > 0);
    none(p);
    await p.close();
  });
}
