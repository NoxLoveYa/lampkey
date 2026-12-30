// The presets page: the grid, the board listbox, the detail, its history and hash, the keys, and many presets at once.

import fs from 'node:fs';
import path from 'node:path';
import { COPIES, base, check, entries, ids, manyBase, nameOf, none, openPage, opening, scenario, sleep } from './harness.mjs';
import { backgroundOk, ground } from './ground.mjs';

// pages/presets.js: with no group picked, each group shows its first cards, fewer where they lie in one column
const FIRST = 6;
const FIRST_NARROW = 4;
const inGroup = (made, list = entries) => list.filter((e) => e.made === made);
/** How many of `list` the grid shows while no group is picked. */
const firstOf = (list) => ['base', 'animated', 'reactive', 'painted'].reduce((n, made) => n + Math.min(FIRST, inGroup(made, list).length), 0);
// a reactive preset whose card shows at once, a ripple of the library's own if there is one: a merge that renames one, or
// gives it another kind, cannot fail the check
const reactive = inGroup('reactive').slice(0, FIRST_NARROW);
const REACTIVE = (reactive.find((e) => e.author === 'Lampkey' && e.id.endsWith('-ripple')) ?? reactive[0]).id;
// a profile with no effect of its name: its `effect/` id is what a link from before its move looks like
const MOVED = entries.find((e) => e.kind === 'profile' && !ids.includes(e.id.replace('profile/', 'effect/'))).id;
const CARD = (id) => `.pcard[data-id="${id}"]`;
const dataLive = `document.querySelectorAll('.pcard[data-live]').length`;
// card-hub.js: at most CAP cards hold a live preview, the ones nearest the middle of the screen; the rest on screen get a still frame
const CAP = 12;
const nearScreen = `[...document.querySelectorAll('.pcard')].filter((c) => { if (c.offsetParent === null) return false; const r = c.getBoundingClientRect(); return r.bottom > -60 && r.top < innerHeight + 60; })`;
const wantLive = `Math.min(${CAP}, ${nearScreen}.length)`;
// cards near the screen whose canvas holds no picture at all
const blankNear = `${nearScreen}.filter((c) => { const cv = c.querySelector('canvas'); const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; for (let i = 3; i < d.length; i += 4) if (d[i]) return false; return true; }).length`;
// The page has followed the last change of view: the live cards are cards near the screen, as many as there should be, each
// card there has its picture and the opening plays where it can be seen. `dataLive === wantLive` alone can hold before the
// page has looked, with the cards of the view before; a card that goes live later draws its first pictures then.
const standing = `(() => { const near = ${nearScreen}; const live = [...document.querySelectorAll('.pcard[data-live]')]; const line = document.querySelector('#shelf').getBoundingClientRect(); return live.length === ${wantLive} && live.every((c) => near.includes(c)) && ${blankNear} === 0 && (${opening} > 0) === (line.bottom > 0 && line.top < innerHeight); })()`;

export async function presetsChecks() {
  await scenario('presets grid', async () => {
    const p = await openPage(`${base}presets.html`);
    p.name = 'presets';
    await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
    await p.settled();
    await backgroundOk(p, 'presets');
    check('presets: the opening plays a line of keyboards', await p.reaches('the opening', `${opening} > 0`), await p.ev('JSON.stringify(__presets.trail)'));
    const total = await p.ev(`document.querySelectorAll('.pcard').length`);
    const shown = `[...document.querySelectorAll('.pcard')].filter((c) => !c.hidden).length`;
    check('presets: each group shows its first cards, and its count the rest', await p.ev(shown) === firstOf(entries) && await p.ev(`[...document.querySelectorAll('.pr-sec__h span')].reduce((n, s) => n + Number(s.textContent), 0)`) === ids.length, `${await p.ev(shown)} of ${ids.length} shown`);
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
    // the hint comes with the card's own file, which a card scrolled to only now has still to load
    check('presets: a reactive card shows its hint', await p.reaches('the hint', `getComputedStyle(document.querySelector('${CARD(REACTIVE)} .pcard__hint')).display !== 'none'`, 20000));
    // the page lets go of its own presses within 140 ms: a key still down 400 ms later is the visitor's
    const board = await p.ev(`fetch('gen/layouts/generic/ansi-full.json').then((r) => r.json()).then((l) => ({ w: l.keys.findIndex((k) => k.id === 'KeyW'), count: l.keys.length }))`);
    await p.key('KeyW', 'w', false);
    await sleep(400);
    check('presets: a hovered reactive card takes the visitor\'s keys', await p.ev(`__site.heldOn(${board.count}).includes(${board.w})`), await p.ev(`JSON.stringify(__site.heldOn(${board.count}))`));
    // Ctrl held while the key comes up: it comes up all the same
    await p.release('KeyW', 'w', 2);
    check('presets: a key released while Ctrl is held is let go on the card', await p.reaches('the release', `!__site.heldOn(${board.count}).includes(${board.w})`, 3000));

    // search and filters hide cards and give their previews back; no extra preview is left behind
    const type = (q) => p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = ${JSON.stringify(q)}; e.dispatchEvent(new Event('input')); })()`);
    await type('zzzz');
    check('presets: a search without a match hides every card and shows the note', await p.ev(`[...document.querySelectorAll('.pcard')].every((c) => c.hidden) && !document.querySelector('#pr-empty').hidden`));
    await p.waitFor('the previews to be given back', `${dataLive} === 0`);
    check('presets: hidden cards give their previews back', await p.liveIs(0), JSON.stringify(await p.stats()));
    const needle = nameOf(REACTIVE).toLowerCase();
    const hits = firstOf(entries.filter((e) => [e.name, e.author, e.description, ...e.tags, ...e.layers.map((l) => l.effect)].join(' ').toLowerCase().includes(needle)));
    await type(needle);
    check(`presets: a search for "${needle}" shows ${hits} match(es) and live previews follow`, hits > 0 && await p.reaches('the matches live', `${shown} === ${hits} && ${dataLive} === ${wantLive}`) && await p.liveIs(0), `${await p.ev(shown)} shown, ${await p.ev(dataLive)} live`);
    await type('');
    check('presets: clearing the search brings the cards back, live equals the cards near the screen', await p.reaches('the cards back', `${shown} === ${firstOf(entries)} && ${dataLive} === ${wantLive}`) && await p.liveIs(0));
    await p.ev(`scrollTo({ top: 0, behavior: 'instant' })`);
    await p.clickAt('input[name="made"][value="base"]');
    await p.waitFor('one group only', `document.querySelector('#pr-sec-reactive').closest('section').hidden && ${shown} === ${inGroup('base').length}`);
    await p.waitFor('the other previews given back', `${dataLive} === ${wantLive} && !${nearScreen}.some((c) => !c.closest('section').querySelector('#pr-sec-base'))`);
    check('presets: picking a group shows all of it and leaves only the visible cards live', await p.liveIs(0));
    await p.clickAt('input[name="made"][value="all"]');
    await p.waitFor('the first cards live again', `${shown} === ${firstOf(entries)} && ${dataLive} === ${wantLive}`);
    const long = ['animated', 'reactive', 'painted', 'base'].find((made) => inGroup(made).length > FIRST);
    if (long) {
      await p.ev(`document.querySelector('#pr-sec-${long}').closest('section').querySelector('.pr-sec__all button').click()`);
      check('presets: "Show all" picks its group, shows every card of it and moves the focus there', await p.reaches('the whole group', `${shown} === ${inGroup(long).length} && document.activeElement.value === '${long}' && document.activeElement.checked`, 5000));
      await p.clickAt('input[name="made"][value="all"]');
      await p.waitFor('the first cards live again', `${shown} === ${firstOf(entries)} && ${dataLive} === ${wantLive}`);
    }

    // pause the grid: nothing moves, the clock never goes back; play again
    // __site.render counts every preview of the site: the pages prepared in the background must be done first, and the grid
    // must have caught up with the view
    await p.ready();
    await p.waitFor('the grid to stand', standing);
    await p.settled();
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
    // the board changes under the open detail; the listbox is behind the modal dialog and takes no focus or keys there
    const shownOn = await p.ev(`document.querySelector('${btn}').dataset.value`);
    await p.ev(`document.querySelector('${btn}').click()`);
    await p.ev(`[...document.querySelectorAll('#pr-lb .lb__opt')].at(-1).click()`);
    await p.waitFor('the last board', `document.querySelector('${btn}').dataset.value !== ${JSON.stringify(shownOn)}`);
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
    check('presets: the deep link opens the detail, no error shown', await p.ev(`document.querySelector('#pr-error').hidden && !document.querySelector('#pr-hint').hidden`));
    check('presets: only the cards and the detail\'s board hold a preview', await p.liveIs(1), JSON.stringify(await p.stats()));
    check('presets: at most 4 live WebGL contexts with the detail open', (await p.stats()).contexts <= 4, `${(await p.stats()).contexts}`);

    // switch presets while it is open: no preview is left behind
    const some = ids.slice(0, 12); // a fixed number: a larger library must not run the check out of time
    for (let k = 0; k < 3; k++) {
      for (const id of some) {
        await p.ev(`document.querySelector('${CARD(id)} .pcard__btn').click()`);
        await p.waitFor(id, `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(id))}`);
      }
    }
    await p.settled();
    check(`presets: ${3 * some.length} switches leave one preview for the detail`, await p.liveIs(1), JSON.stringify(await p.stats()));
    check('presets: the hash follows the selection', (await p.ev('location.hash')) === `#${some.at(-1)}`);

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
    // the close event comes with a frame, and a runner without a GPU can take seconds for the one that brings the grid back
    await p.waitFor('the close handler', `location.hash === ''`).catch(() => {});
    check('presets: the focus returns to the card that opened it', await p.ev(`document.activeElement && document.activeElement.closest('.pcard') && document.activeElement.closest('.pcard').dataset.id === ${JSON.stringify(REACTIVE)}`));
    check('presets: closing the detail clears the hash', (await p.ev('location.hash')) === '');
    await p.settled();
    check('presets: closing the detail gives its preview back', await p.liveIs(0), JSON.stringify(await p.stats()));
    none(p);
    await p.close();
  });

  // A file that takes long: the detail speaks of the preset asked for, never of the one before, and the page goes on.
  await scenario('presets slow file', async () => {
    const [a, b] = ids;
    const hold = (url) => url.endsWith(`/${b}.json`);
    const state = `JSON.stringify({ name: document.querySelector('#pr-name').textContent, download: !document.querySelector('#pr-download').hidden })`;
    const bare = (id) => JSON.stringify({ name: nameOf(id), download: false });
    const p = await openPage(`${base}presets.html`, { hold });
    p.name = 'presets (slow file)';
    await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
    await p.ev(`document.querySelector('${CARD(a)} .pcard__btn').click()`);
    await p.waitFor('the first preset', `!document.querySelector('#pr-download').hidden`);
    await p.ev(`document.querySelector('#pr-dialog').close()`);
    await p.waitFor('the detail closed', `!document.querySelector('#pr-dialog').open && location.hash === ''`);
    const after = await p.ev(`(() => { document.querySelector('${CARD(b)} .pcard__btn').click(); return ${state}; })()`);
    check('presets: while a file is on its way the detail names it and offers no download', after === bare(b), after);
    none(p);
    await p.close();

    const q = await openPage(`${base}presets.html#${b}`, { hold });
    q.name = 'presets (slow deep link)';
    await q.waitFor('the detail', `document.querySelector('#pr-dialog').open`);
    check('presets: a first open on a slow line names the preset', await q.reaches('the name', `${state} === ${JSON.stringify(bare(b))}`, 3000), await q.ev(state));
    await q.ev(`location.hash = ${JSON.stringify(a)}`);
    check('presets: a deep link still on its way does not hold up the next one', await q.reaches('the other preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(a))}`, 5000), await q.ev(state));
    none(q);
    await q.close();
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
    const [firstId, lastId] = await p.ev(`(() => { const c = document.querySelectorAll('.pcard:not([hidden])'); return [c[0].dataset.id, c[c.length - 1].dataset.id]; })()`);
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

}

/** The second half of the presets page: a group of its own, so that both run at once. */
export async function presetsMoreChecks() {
  await scenario('presets reduced motion', async () => {
    const p = await openPage(`${base}presets.html`, { reduced: true });
    p.name = 'presets (reduced motion)';
    await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
    await p.ready(); // no page is prepared behind the counts below
    await p.waitFor('the grid to stand', standing);
    await p.settled();
    check('presets (reduced motion): the grid pause starts pressed', await p.ev(`document.querySelector('#pr-grid-pause').getAttribute('aria-pressed') === 'true'`));
    const r0 = (await p.stats()).render;
    await sleep(600);
    check('presets (reduced motion): the cards are still pictures', (await p.stats()).render === r0, `${(await p.stats()).render - r0} frames`);
    const g0 = await ground(p);
    await sleep(600);
    check('presets (reduced motion): the background is a still gradient', (await ground(p)).frames === g0.frames, `${g0.frames} -> ${(await ground(p)).frames}`);
    await p.clickAt('input[name="made"][value="base"]');
    await p.waitFor('the radio button focused', `document.activeElement && document.activeElement.type === 'radio'`);
    await p.clickAt('input[name="made"][value="all"]');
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
    check('presets: Esc closes the detail and the page is still there', await p.reaches('the detail closed', `!document.querySelector('#pr-dialog').open && location.hash === ''`), await p.ev(`JSON.stringify({ open: document.querySelector('#pr-dialog').open, hash: location.hash, state: history.state, n: history.length, url: location.href })`));
    // a hash typed over an open preset is an entry of its own: closing must show the grid, not the preset before
    await open(ids[0]);
    await p.ev(`location.hash = ${JSON.stringify(ids[1])}`);
    await p.waitFor('the other preset', `document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(ids[1]))}`);
    await p.clickAt('#pr-close');
    check('presets: "All presets" after a changed hash shows the grid', await p.reaches('the grid', `!document.querySelector('#pr-dialog').open && location.hash === ''`, 3000), await p.ev(`JSON.stringify({ open: document.querySelector('#pr-dialog').open, hash: location.hash, state: history.state })`));
    await open(ids[0]);
    await p.ev(`location.hash = 'effect/no-such-preset'`);
    check('presets: a hash that is no preset closes the detail', await p.reaches('the grid', `!document.querySelector('#pr-dialog').open`, 3000));
    none(p);
    await p.close();
  });

  // The dialog's `close` event comes with a frame, seconds late on a machine without a GPU: here it waits until let go.
  await scenario('presets late close', async () => {
    const before = `{ const add = HTMLDialogElement.prototype.addEventListener; const held = window.__held = []; HTMLDialogElement.prototype.addEventListener = function (type, fn, o) { return add.call(this, type, type === 'close' ? (e) => held.push(() => fn(e)) : fn, o); }; }`;
    const p = await openPage(`${base}presets.html`, { before });
    p.name = 'presets (late close)';
    await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
    const title = await p.ev('document.title');
    const open = `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(ids[0]))}`;
    const state = () => p.ev(`JSON.stringify({ open: document.querySelector('#pr-dialog').open, hash: location.hash, title: document.title })`);
    await p.ev(`document.querySelector('${CARD(ids[0])} .pcard__btn').click()`);
    await p.waitFor('the detail', open);
    await p.ev('history.back()');
    check('presets: Back is done with the detail before its close event has come', await p.reaches('the page as before', `!document.querySelector('#pr-dialog').open && location.hash === '' && document.title === ${JSON.stringify(title)}`, 5000), await state());
    await p.ev('history.forward()');
    const again = await p.reaches('the detail again', open, 5000);
    await p.ev('window.__held.splice(0).forEach((late) => late())');
    check('presets: Forward right after Back opens the preset again, and the late event leaves it open', again && await p.ev(`${open} && location.hash === '#${ids[0]}'`), await state());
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
    p.name = 'presets (many)';
    await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
    await p.settled();
    const total = await p.ev(`document.querySelectorAll('.pcard').length`);
    // a whole group: enough cards for this screen
    await p.ev(`document.querySelector('input[name="made"][value="base"]').click()`);
    await p.ev(`document.querySelector('#pr-sec-base').scrollIntoView({ block: 'start', behavior: 'instant' })`);
    await p.settled();
    const near = await p.ev(`${nearScreen}.length`);
    check('presets (many): more cards are near the screen than the live limit', total === entries.length * COPIES && near > CAP, `${total} cards, ${near} near the screen`);
    check(`presets (many): ${CAP} cards are live, no more`, await p.reaches('the live cards', `${dataLive} === ${CAP}`) && await p.liveIs(0), `${await p.ev(dataLive)} live`);
    check('presets (many): every card near the screen shows a picture, the live ones too', await p.reaches('no blank card', `${blankNear} === 0`), `${await p.ev(blankNear)} of ${near} blank`);
    const btn = '#pr-lb .lb__btn';
    await p.ev(`document.querySelector('${btn}').click()`);
    await p.ev(`document.querySelector('.lb__opt[data-id="generic/ansi-60"]').click()`);
    await p.waitFor('the board', `document.querySelector('${btn}').dataset.value === 'generic/ansi-60'`);
    await p.settled();
    check('presets (many): a new board draws the cards beyond the live limit again', await p.reaches('no blank card', `${blankNear} === 0 && ${dataLive} === ${CAP}`), `${await p.ev(blankNear)} blank, ${await p.ev(dataLive)} live`);
    // by shape: where frames come slowly the drawn cards shrink and the others follow with their next picture
    check('presets (many): the cards hold the new board\'s shape', await p.ev(`(() => { const [a, ...rest] = [...document.querySelectorAll('.pcard canvas')].filter((c) => c.width > 1).map((c) => c.width / c.height); return rest.every((r) => Math.abs(r - a) < 0.02); })()`));
    none(p);
    await p.close();
  });

  // 60 / 80 % boards have the slots `Space.n` and no `Space`: the Space key presses the bar, on a card and in the detail.
  // The engine lights every slot for a press on one (native test in effects); here the page only has to send it.
  // SHOT_DIR=<folder> also saves a picture of the card and of the detail board.
  // The page lets go of a key 140 ms after it pressed it, in the same frame where frames come slower than that: no look
  // from outside sees the key down then. While `__steady(true)` the page's clock moves 120 ms a frame at most.
  const STEADY = `{ const raf = requestAnimationFrame.bind(window), real = performance.now.bind(performance); let most = 0, lag = 0, last = 0; window.__steady = (on) => { most = on ? 120 : 0; }; performance.now = () => real() - lag; window.requestAnimationFrame = (cb) => raf((ts) => { if (ts !== last) { if (most && last && ts - last > most) lag += ts - last - most; last = ts; } cb(ts - lag); }); }`;
  await scenario('space bar', async () => {
    const layoutId = 'wooting/60he-ansi';
    const btn = '#pr-lb .lb__btn';
    const p = await openPage(`${base}presets.html`, { before: STEADY });
    p.name = 'presets (space bar)';
    await p.waitFor('the tool', `!document.querySelector('#pr-tool').hidden && ${dataLive} > 0`);
    await p.ev(`document.querySelector('${btn}').click()`);
    await p.ev(`document.querySelector('.lb__opt[data-id="${layoutId}"]').click()`);
    const slots = await p.ev(`fetch('gen/layouts/${layoutId}.json').then((r) => r.json()).then((l) => ({ bar: l.keys.flatMap((k, i) => (/^Space\\.\\d$/.test(k.id) ? [i] : [])), space: l.keys.some((k) => k.id === 'Space'), count: l.keys.length }))`);
    const first = slots.bar[0];
    check('space bar: the layout has a split bar and no Space key', slots.bar.length > 1 && !slots.space, `${slots.bar.length} slots`);
    // the listbox shows the new name before the board's file is here
    await p.waitFor('the cards on the 60 % board', `__site.boards(${slots.count}) > 0`);
    await p.settled();
    // picking the board left the focus on the listbox button, and Space on a button is the button's
    await p.ev('document.activeElement.blur()');
    // The page presses the same slot by itself on many boards. `__site.took`: the preview that took the visitor's key,
    // the one a key went down on while the page handled the keydown.
    await p.ev(`(() => { addEventListener('keydown', () => { __site.down = 0; }, true); addEventListener('keydown', () => { __site.took = __site.down; }); let n = 0; const tick = () => { __site.frames = ++n; requestAnimationFrame(tick); }; requestAnimationFrame(tick); })()`);
    // what a failure needs to be read from the log: cards live, the picture width (840, or 520 on a slow machine), frames
    const state = `JSON.stringify({ hub: window.__presets.hub(), frames: __site.frames, ms: Math.round(Date.now() - performance.timeOrigin), focus: document.activeElement.className || document.activeElement.tagName, hovered: [...document.querySelectorAll('.pcard:hover')].map((c) => c.dataset.id), took: __site.took, held: __site.heldOn(${slots.count}), renders: __site.render })`;
    const pressed = async () => {
      await p.ev('__site.took = 0');
      await p.key('Space', ' ', false);
      await p.waitFor('the press reaches the engine', '__site.took', 3000).catch(() => false);
      await sleep(400);
      return p.ev(`__site.holds(__site.took, ${first})`);
    };
    const shot = async (sel, name) => {
      if (!process.env.SHOT_DIR) return;
      const { x, y, width, height } = await p.ev(`(() => { const b = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return { x: b.x + scrollX, y: b.y + scrollY, width: b.width, height: b.height }; })()`);
      const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png', clip: { x, y, width, height, scale: 2 } });
      fs.writeFileSync(path.join(process.env.SHOT_DIR, name), Buffer.from(data, 'base64'));
    };

    // the pointer rests on the card's name, on no key: over the board it would press the key under it, the bar too
    await p.hover(`${CARD(REACTIVE)} .pcard__text`);
    await p.waitFor('the reactive card hovered and live', `document.querySelector('${CARD(REACTIVE)}').matches(':hover[data-live]')`);
    check('space bar: the Space key presses the hovered card', await pressed(), await p.ev(state));
    await shot(`${CARD(REACTIVE)} canvas`, 'space-bar-card.png');
    await p.key('Space', ' ');

    // The visitor presses the key the page is pressing by itself on that card at that moment and holds it while the page's
    // presses go on for a whole round: it stays down until the visitor lets go.
    // It is the only card, so that every key held on this board is one of its own.
    await p.ev(`(() => { const e = document.querySelector('#pr-search'); e.value = ${JSON.stringify(nameOf(REACTIVE))}; e.dispatchEvent(new Event('input')); })()`);
    await p.waitFor('the one card live', `${dataLive} === 1`);
    await p.hover(`${CARD(REACTIVE)} .pcard__text`);
    await p.waitFor('no key held', `__site.heldOn(${slots.count}).length === 0`);
    const cardKept = await p.ev(`new Promise((res, rej) => {
      const key = (type) => document.body.dispatchEvent(new KeyboardEvent(type, { code: 'Space', key: ' ', bubbles: true }));
      const down = () => __site.heldOn(${slots.count});
      const end = Date.now() + 40000;
      let card = 0; // the preview the visitor holds the bar on
      __steady(true);
      let from = 0;
      let others = 0; // presses of the page after its pause, while the visitor holds the bar
      // counted at the engine: a slow frame makes a press and its release at once, and no look in between sees it
      const look = () => {
        if (!card && down().includes(${first})) { key('keydown'); __steady(false); card = __site.took; from = __site.downs(card); }
        else if (card) {
          others = __site.downs(card) - from;
          if (!__site.holds(card, ${first})) return res({ others, kept: false });
          if (others > 8) { key('keyup'); return res({ others, kept: true, after: __site.holds(card, ${first}) }); }
        }
        if (Date.now() > end) return rej(new Error((card ? 'the page stopped pressing keys: ' + others : 'the page never pressed the bar by itself') + ' ' + ${state}));
        setTimeout(look, 0);
      };
      look();
    })`);
    check('space bar: a key the visitor holds on a hovered card is not let go by the page\'s own presses', cardKept.kept && !cardKept.after, `${JSON.stringify(cardKept)} ${await p.ev(state)}`);

    await p.ev(`document.querySelector('${CARD(REACTIVE)} .pcard__btn').click()`);
    await p.waitFor('the detail', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(REACTIVE))}`);
    await p.settled();
    await p.ev('document.activeElement.blur()');
    // the visitor presses the key the page is pressing by itself at that moment: it stays down until the visitor lets go
    const kept = await p.ev(`new Promise((res, rej) => {
      const key = (type) => document.body.dispatchEvent(new KeyboardEvent(type, { code: 'Space', key: ' ', bubbles: true }));
      const end = Date.now() + 40000; // the page's first press of the bar is some 30 steady frames away
      __steady(true);
      const look = () => {
        if (__site.heldOn(${slots.count}).includes(${first})) {
          key('keydown');
          __steady(false);
          const board = __site.took;
          const from = __site.render;
          const after = () => { if (__site.render < from + 16) return setTimeout(after, 20); const held = __site.holds(board, ${first}); key('keyup'); res(held); };
          after();
        } else if (Date.now() > end) rej(new Error('the page never pressed the bar by itself ' + ${state}));
        else setTimeout(look, 0);
      };
      look();
    })`);
    check('space bar: a press during the page\'s own press of the same key stays down', kept, await p.ev(state));
    check('space bar: the Space key presses the detail preview', await pressed(), await p.ev(state));
    await shot('#pr-dialog canvas', 'space-bar.png');
    await p.key('Space', ' ');
    none(p);
    await p.close();
  });

  await scenario('presets old link', async () => {
    const p = await openPage(`${base}presets.html#${MOVED.replace('profile/', 'effect/')}`);
    p.name = 'presets (old link)';
    check('presets: a link to the effect a preset was opens the profile it is now', await p.reaches('the preset', `document.querySelector('#pr-dialog').open && document.querySelector('#pr-name').textContent === ${JSON.stringify(nameOf(MOVED))} && !document.querySelector('#pr-download').hidden`, 20000));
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
}
