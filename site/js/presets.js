// The presets page: an opening with a line of playing keyboards (presets/shelf.js), a filter bar that stays in reach
// (presets/filters.js) and a grid of live cards. A card plays its preset only while it is on screen (card-hub.js, one
// WebGL context for all cards); opening one shows it on a large keyboard (presets/detail.js).
// Deep link: presets.html#<kind>/<slug>.

import { engineReady, loadPresetIndex, loadLayoutList, loadLayout, groupLayouts, DEFAULT_LAYOUT, PRESET_ID } from './data.js';
import { createCardHub } from './card-hub.js';
import { startFluid } from './fluid.js';
import { createListbox } from './listbox.js';
import { motion } from './motion.js';
import { menu } from './nav.js';
import { createDetail } from './presets/detail.js';
import { createFilters } from './presets/filters.js';
import { createShelf } from './presets/shelf.js';

const $ = (s) => document.querySelector(s);
const GROUPS = [['profile', 'Profiles'], ['effect', 'Effects']];

let index;
let hub;
let shelf = null;
let detail;
let filters;
let boardId = DEFAULT_LAYOUT; // the board the grid and the detail are drawn on
let boardToken = 0; // the latest board pick: an older one that finishes later is dropped
let boards = new Set(); // ids of the boards on offer
let boardPicker;
const cards = new Map(); // preset id -> its list item
const sections = new Map(); // kind -> { el, count }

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

// ---- the grid ---------------------------------------------------------------------------------------------------
function card(p) {
  const canvas = el('canvas', { 'aria-hidden': 'true' });
  const btn = el('button', { type: 'button', class: 'pcard__btn', 'aria-haspopup': 'dialog' },
    canvas,
    el('span', { class: 'pcard__text' }, el('b', { text: p.name }), el('small', { text: p.description || `By ${p.author || 'unknown'}` })),
    el('span', { class: 'pcard__hint', 'aria-hidden': 'true' }, el('span', { class: 'key', text: 'A' }), 'Press keys'));
  btn.addEventListener('click', () => detail.open(p.id, true, btn));
  const li = el('li', { class: 'pcard sheet', 'data-id': p.id }, btn);
  cards.set(p.id, li);
  hub.add(li, canvas, p.id);
  return li;
}

// Every card is built once; a search or a filter only hides cards (a hidden card gives its preview back).
function buildGrid() {
  const nodes = [];
  for (const [kind, title] of GROUPS) {
    const items = index.presets.filter((p) => p.kind === kind);
    if (!items.length) continue;
    const count = el('span');
    const heading = `pr-sec-${kind}`;
    const section = el('section', { class: 'pr-sec', 'aria-labelledby': heading },
      el('h2', { class: 'pr-sec__h', id: heading, 'data-calm': '0.13' }, title, count),
      el('ul', { class: 'pr-cards', 'data-kind': kind }, ...items.map(card)));
    sections.set(kind, { el: section, count, list: section.lastElementChild });
    nodes.push(section);
  }
  nodes.at(-1)?.lastElementChild.append(share);
  $('#pr-grid').replaceChildren(...nodes);
  new ResizeObserver(fillRows).observe($('#pr-grid'));
}

// No card stands alone beside an empty space: an odd profile takes a whole row, and the invitation at the end of the
// last list takes the rest of its last row.
const share = el('li', { class: 'share sheet' },
  el('div', {}, el('h3', { text: 'Share your own' }), el('p', { text: 'A preset is one JSON file under CC0. Send it as a pull request.' })),
  el('a', { class: 'cap cap--small', href: 'https://github.com/NoxLoveYa/led-setter/blob/main/presets/README.md', text: 'How to share' }));

function fillRows() {
  const profiles = [...document.querySelectorAll('[data-kind="profile"] > .pcard:not([hidden])')];
  for (const li of document.querySelectorAll('.pcard--wide')) li.classList.toggle('pcard--wide', li === profiles[0] && profiles.length % 2 === 1);
  if (profiles.length % 2) profiles[0].classList.add('pcard--wide');
  const list = share.parentElement;
  const columns = getComputedStyle(list).gridTemplateColumns.split(' ').length;
  const shown = list.querySelectorAll('.pcard:not([hidden])').length;
  share.style.setProperty('--span', String(columns - (shown % columns)));
}

function renderGrid() {
  const shown = { profile: 0, effect: 0 };
  for (const p of index.presets) {
    const show = filters.matches(p);
    cards.get(p.id).hidden = !show;
    if (show) shown[p.kind]++;
  }
  for (const [kind, s] of sections) {
    s.el.hidden = shown[kind] === 0;
    s.count.textContent = String(shown[kind]);
  }
  fillRows();
  const total = shown.profile + shown.effect;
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
    const [{ layout, text }, source] = await Promise.all([loadLayout(id), sourceText(byId(detail.id), id)]);
    if (token !== boardToken) return;
    boardId = id;
    showBoardError('');
    hub.setLayout(layout, text);
    detail.setLayout(layout, text, source);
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
  return PRESET_ID.test(id) && byId(id) ? id : null;
}

// The steps main() has passed and what the grid says of itself: a stalled page (the check reads this) shows where.
const trail = [];
window.__presets = { trail, hub: () => (hub ? hub.stats() : null) };
const step = (name) => trail.push(name);

async function main() {
  step('start');
  const ground = startFluid($('#ground-canvas'));
  step('fluid');
  menu();
  motion.bind($('#motion-toggle'));
  motion.bind($('#pr-grid-pause'));
  motion.bind($('#pr-pause'));
  let engine;
  let layoutList;
  [engine, index, layoutList] = await Promise.all([engineReady(), loadPresetIndex(), loadLayoutList()]);
  step('data');
  const first = await loadLayout(DEFAULT_LAYOUT);
  step('layout');
  boards = new Set(layoutList.map((l) => l.id));
  hub = createCardHub({ engine, base: index.base, layout: first.layout, layoutText: first.text, paused: motion.paused, source: (id) => sourceText(byId(id), boardId) });
  motion.subscribe((paused) => hub.setPaused(paused));

  boardPicker = createListbox({
    root: $('#pr-lb'),
    label: 'Preview on',
    groups: groupLayouts(layoutList).map((g) => ({ key: g.key, title: g.title, items: g.layouts.map((l) => ({ id: l.id, label: l.name || l.id })) })),
    value: DEFAULT_LAYOUT,
    onChange: useBoard,
  });
  boardPicker.button.id = 'pr-layout';

  const cover = (covered) => {
    hub.suspend(covered);
    if (shelf) shelf.suspend(covered);
    if (ground) ground.remeasure();
  };
  detail = createDetail({ engine, index, boardId: () => boardId, source: sourceText, onOpen: () => cover(true), onClose: () => cover(false) });
  $('#pr-dialog').addEventListener('scroll', () => { if (ground) ground.remeasure(); }, { passive: true });

  filters = createFilters(index.presets, showResults);
  buildGrid();
  step('grid');
  renderGrid();
  step('rendered');
  $('#pr-loading').hidden = true;
  $('#pr-tool').hidden = false;
  step('shown');
  addEventListener('hashchange', () => {
    const next = fromHash();
    if (!next) detail.close();
    else if (next !== detail.id) detail.open(next, false);
  });
  // not awaited: a slow or failed file must not hold up the rest of the page; the dialog says what went wrong
  const id = fromHash();
  if (id) detail.open(id, false, cards.get(id).querySelector('button'));

  // the opening comes last: the grid works without it
  shelf = await createShelf({ engine, index, host: $('#shelf'), label: $('#shelf-label'), open: (preset) => detail.open(preset, true, cards.get(preset).querySelector('button')) }).catch((e) => {
    console.warn(e);
    return null;
  });
  if (shelf && detail.id) shelf.suspend(true);
  step('shelf');
}

main().catch((e) => {
  step(`failed: ${e && e.message ? e.message : e}`);
  console.warn(e);
  $('#pr-loading').textContent = 'The presets could not be loaded. Reload the page to try again.';
});
