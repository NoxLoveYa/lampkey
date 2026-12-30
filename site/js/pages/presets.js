// Presets: an opening with a line of playing keyboards (presets/shelf.js), a filter bar that stays in reach
// (presets/filters.js) and a grid of live cards, in groups by what a preset is made of. With no group picked each shows its
// first cards and a button for the rest. A card plays its preset only while it is on screen (card-hub.js, one
// WebGL context for all cards); opening one shows it on a large keyboard (presets/detail.js).
// Deep link: presets.html#<kind>/<slug>.

import { loadLayoutList, loadLayout, loadBrands, findPreset, groupLayouts, DEFAULT_LAYOUT, PRESET_ID } from '../data.js';
import { createCardHub, VIEW } from '../card-hub.js';
import { createListbox } from '../listbox.js';
import { motion } from '../motion.js';
import { createDetail } from '../presets/detail.js';
import { createFilters } from '../presets/filters.js';
import { createShelf, shelfView } from '../presets/shelf.js';

const $ = (s) => document.querySelector(s);
const GROUPS = [
  ['animated', 'Base + animated', 'A base with a layer that moves over it.'],
  ['reactive', 'Base + reactive', 'A base with a layer that answers your typing.'],
  ['painted', 'Base + painted', 'A base with keys coloured by hand.'],
  ['base', 'Base only', 'One effect that lights the whole keyboard.'],
];
const FIRST = 6; // cards a group shows while no group is picked
const FIRST_NARROW = 4; // and where they lie in one column

let index;
let hub;
let shelf = null;
let detail;
let filters;
let boardId = DEFAULT_LAYOUT; // the board the grid and the detail are drawn on
let boardToken = 0; // the latest board pick: an older one that finishes later is dropped
let boards = new Set(); // ids of the boards on offer
let boardPicker;
let shown = false; // the page is the one shown
const cards = new Map(); // preset id -> its list item
const sections = new Map(); // group -> { el, count, list, all }

const el = (tag, attrs = {}, ...kids) => {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'text') n.textContent = v;
    else n.setAttribute(k, v);
  }
  n.append(...kids);
  return n;
};
const byId = (id) => index.presets.find((p) => p.id === id);
/** Where the focus goes when the detail of a preset closes: its card, the button that brings the card up, else the search. */
const openerOf = (id) => {
  if (!cards.get(id).hidden) return cards.get(id).querySelector('button');
  const { all } = sections.get(byId(id).made);
  return all.closest('[hidden]') ? $('#pr-search') : all; // a filter may hide the button too
};

// ---- the grid ---------------------------------------------------------------------------------------------------
function card(p) {
  const canvas = el('canvas', { 'aria-hidden': 'true' });
  const btn = el('button', { type: 'button', class: 'pcard__btn', 'aria-haspopup': 'dialog' },
    canvas,
    el('span', { class: 'pcard__text' }, el('b', { text: p.name }), el('small', { text: p.description || `By ${p.author || 'unknown'}` })),
    el('span', { class: 'pcard__hint', 'aria-hidden': 'true' }, el('span', { class: 'key', text: 'A' }), 'Press keys'));
  btn.addEventListener('click', () => detail.open(p.id, true, btn, { slot: canvas, view: () => VIEW }));
  const li = el('li', { class: 'pcard sheet', 'data-id': p.id }, btn);
  cards.set(p.id, li);
  hub.add(li, canvas, p.id);
  return li;
}

// Every card is built once; a search or a filter only hides cards (a hidden card gives its preview back).
function buildGrid() {
  const nodes = [];
  for (const [made, title, words] of GROUPS) {
    const items = index.presets.filter((p) => p.made === made);
    if (!items.length) continue;
    const count = el('span');
    const heading = `pr-sec-${made}`;
    const list = el('ul', { class: 'pr-cards' }, ...items.map(card));
    const all = el('button', { type: 'button', class: 'cap' });
    all.addEventListener('click', () => filters.pick(made));
    const section = el('section', { class: 'pr-sec', 'aria-labelledby': heading },
      el('div', { class: 'pr-sec__top', 'data-calm': '0.1' }, el('h2', { class: 'pr-sec__h', id: heading }, title, count), el('p', { text: words })),
      list);
    list.append(el('li', { class: 'pr-sec__all' }, all));
    sections.set(made, { el: section, count, list, all });
    nodes.push(section);
  }
  $('#pr-grid').replaceChildren(...nodes);
  new ResizeObserver(() => { if (shown) renderGrid(); }).observe($('#pr-grid'));
}

// The invitation at the end of the last list takes the rest of its last row.
const share = el('li', { class: 'share sheet' },
  el('div', {}, el('h3', { text: 'Share your own' }), el('p', { text: 'A preset is one JSON file under CC0. Send it as a pull request.' })),
  el('a', { class: 'cap cap--small', href: 'https://github.com/NoxLoveYa/lampkey/blob/main/presets/README.md', text: 'How to share' }));

function renderGrid() {
  const narrow = matchMedia('(max-width: 759px)').matches;
  const most = filters.made === 'all' ? (narrow ? FIRST_NARROW : FIRST) : Infinity;
  let total = 0;
  let last = null;
  for (const [made, s] of sections) {
    const found = index.presets.filter((p) => p.made === made && filters.matches(p));
    const seen = new Set(found.slice(0, most).map((p) => cards.get(p.id)));
    for (const li of s.list.querySelectorAll('.pcard')) {
      li.hidden = !seen.has(li);
      li.classList.toggle('pcard--wide', seen.size === 1 && seen.has(li));
    }
    s.list.classList.toggle('pr-cards--two', [1, 2, 4].includes(seen.size));
    s.el.hidden = !found.length;
    s.count.textContent = String(found.length);
    s.all.parentElement.hidden = seen.size === found.length;
    s.all.textContent = `Show all ${found.length}`;
    total += found.length;
    if (found.length) last = s.list;
  }
  if (last) {
    if (last.lastElementChild !== share) last.append(share); // moving it would drop the focus from its link
    const columns = getComputedStyle(last).gridTemplateColumns.split(' ').length;
    const cardsIn = last.querySelectorAll('.pcard:not([hidden])').length;
    share.style.setProperty('--span', String(columns - (cardsIn % columns)));
  }
  $('#pr-empty').hidden = total > 0;
  $('#pr-count').textContent = total === index.presets.length ? `${total} presets` : `${total} of ${index.presets.length}`;
}

// A filter changed further down the page: the first match comes up under the bar.
function showResults() {
  renderGrid();
  const top = $('#pr-results').getBoundingClientRect().top - $('#pr-dock').getBoundingClientRect().bottom;
  if (top < 0) scrollBy({ top, behavior: 'instant' });
}

// ---- the board the grid and the detail are drawn on --------------------------------------------------------------
// The layout file the preset was made on, to fit its painted keys to the board `onId`; null when it is that board,
// is not on offer or cannot be loaded (the keys then match by name only).
async function sourceText(p, onId) {
  if (!p || !p.layout || p.layout === onId || !boards.has(p.layout)) return null;
  try {
    return (await loadLayout(p.layout)).text;
  } catch {
    return null;
  }
}

function showBoardError(message) {
  $('#pr-board-error').textContent = message;
  $('#pr-board-error').hidden = !message;
}

async function useBoard(id) {
  const token = ++boardToken;
  try {
    const [on, source] = await Promise.all([loadLayout(id), sourceText(byId(detail.id), id)]);
    if (token !== boardToken) return;
    boardId = id;
    showBoardError('');
    hub.setLayout(on.layout, on.text);
    detail.setLayout(on, source);
  } catch {
    if (token !== boardToken) return;
    boardPicker.setValue(boardId); // the grid is still on the board before
    showBoardError('That board could not be loaded. The grid stays on the one before.');
  }
}

// ---- wiring -----------------------------------------------------------------------------------------------------
function fromHash() {
  let id = '';
  try {
    id = decodeURIComponent(location.hash.slice(1));
  } catch {
    return null; // a malformed escape selects nothing
  }
  return PRESET_ID.test(id) ? findPreset(index.presets, id)?.id ?? null : null;
}

// The steps the page has passed and what the grid says of itself: a stalled page (the check reads this) shows where.
const trail = [];
window.__presets = { trail, hub: () => (hub ? hub.stats() : null) };
const step = (name) => trail.push(name);

/** `site`: what the pages share (app.js). */
export async function presets(site) {
  step('start');
  try {
    return await build(site);
  } catch (e) {
    step(`failed: ${e && e.message ? e.message : e}`);
    throw e; // app.js says it on the page, and tries again on the next visit
  }
}

async function build(site) {
  const { engine, ground, idle } = site;
  let layoutList;
  let first;
  let brands;
  [index, layoutList, first, brands] = await Promise.all([site.library(), loadLayoutList(), loadLayout(DEFAULT_LAYOUT), loadBrands()]);
  step('data');
  // nothing is bound before the files are here: a try that fails leaves nothing to bind twice
  motion.bind($('#pr-grid-pause'));
  motion.bind($('#pr-pause'));
  boards = new Set(layoutList.map((l) => l.id));
  hub = createCardHub({ engine, base: index.base, layout: first.layout, layoutText: first.text, paused: motion.paused, source: (id) => sourceText(byId(id), boardId) });
  motion.subscribe((paused) => hub.setPaused(paused));

  boardPicker = createListbox({
    root: $('#pr-lb'),
    label: 'Preview on',
    groups: groupLayouts(layoutList, brands).map((g) => ({ key: g.key, title: g.title, items: g.layouts.map((l) => ({ id: l.id, label: l.name || l.id })) })),
    value: DEFAULT_LAYOUT,
    onChange: useBoard,
  });
  boardPicker.button.id = 'pr-layout';

  let stage = null;
  let scene = null; // the way of the site's keyboard into the line
  const rest = () => { if (shown && scene && shelf) stage.restAt(scene); };
  // the page moves and holds previews while it is shown and not covered by the detail
  const follow = () => {
    const off = !shown || !!detail.id;
    hub.suspend(off);
    if (shelf) shelf.suspend(off);
    if (ground) ground.remeasure();
    if (!off) rest();
  };
  detail = createDetail({ engine, index, stage: () => site.stage, board: () => loadLayout(boardId), source: sourceText, title: $('#presets').dataset.title, onOpen: follow, onClose: follow });
  $('#pr-dialog').addEventListener('scroll', () => { if (ground) ground.remeasure(); }, { passive: true });

  filters = createFilters(index.presets, showResults);
  buildGrid();
  step('grid');
  renderGrid();
  $('#pr-loading').hidden = true;
  $('#pr-tool').hidden = false;
  step('shown');

  const followHash = () => {
    if (!shown) return;
    const id = fromHash();
    if (!id) detail.close();
    else if (id !== detail.id) detail.open(id, false, openerOf(id));
  };
  addEventListener('hashchange', followHash);

  // the opening comes last: the grid works without it
  const opening = async () => {
    shelf = await createShelf({ engine, index, idle, host: $('#shelf'), label: $('#shelf-label'), open: (id, from) => detail.open(id, true, openerOf(id), from) }).catch((e) => {
      console.warn(e);
      return null;
    });
    if (shelf && shown && !detail.id) shelf.suspend(false);
    step('shelf');
    opened = true;
    await idle(); // the line is on the screen before the large keyboard is built
    await join();
  };
  // The large keyboard comes last and may fail: the grid needs none of it, and the next visit asks again.
  let opened = false;
  let joining = null;
  const join = () => (joining ??= site.stage.then((got) => {
    stage = got;
    if (shown && !detail.id) stage.rest(); // the page before may still have it
    if (shelf) {
      scene = stage.scene({ slot: $('#shelf canvas'), passes: true, sway: 1.6, view: shelfView, lead: shelf.lead, offset: shelf.offset });
      if (!detail.id) rest();
    }
  }).catch((e) => {
    joining = null;
    console.warn(e);
  }));
  const ready = opening();

  return {
    enter(how) {
      shown = true;
      renderGrid();
      const id = fromHash();
      if (scene && !id && how.moving) scene.show(how);
      else if (stage && !id) stage.rest();
      // the large keyboard has not joined yet (the line is slow): what the page before left on it rests all the same
      else if (how.moving && !id) site.stage.then((got) => { if (shown && !stage && !detail.id) got.rest(); }).catch((e) => console.warn(e));
      if (opened) join();
      if (id) followHash(); // not awaited: a slow or failed file must not hold up the page; the dialog says what went wrong
      follow();
    },
    leave() {
      shown = false;
      detail.leave();
      follow();
    },
    async prepare() {
      await ready;
      await hub.prepare(idle);
    },
  };
}
