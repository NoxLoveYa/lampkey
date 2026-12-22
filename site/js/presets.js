// The presets page: a toolbar (search, kind, tags, the board to preview on) over a grid of live cards. A card plays its
// preset only while it is on screen (card-hub.js, one WebGL context for all cards); opening one shows the detail in a
// dialog with the large keyboard. Deep link: presets.html#<kind>/<slug>.

import { engineReady, loadPresetIndex, presetText, loadLayoutList, loadLayout, groupLayouts, DEFAULT_LAYOUT, PRESET_ID, HEX_COLOR } from './data.js';
import { createPlayer, reducedMotion } from './player.js';
import { createCardHub } from './card-hub.js';
import { createListbox } from './listbox.js';
import { ambient } from './ambient.js';
import { startFluid } from './fluid.js';

const $ = (s, r = document) => r.querySelector(s);
const STILL_AT = 1100;
const SHARE_URL = 'https://github.com/NoxLoveYa/led-setter/blob/main/presets/README.md';
const GROUPS = [['profile', 'Profiles'], ['effect', 'Effects']];

const state = { q: '', kind: 'all', tags: new Set(), id: null, text: '', layoutId: DEFAULT_LAYOUT };
let engine;
let index;
let hub;
let player;
let downloadUrl = '';
let openToken = 0;
let boardToken = 0; // the latest board pick: an older one that finishes later is dropped
let pushed = false; // the open detail was pushed on the history: closing it goes Back
let boards = new Set(); // ids of the boards on offer
let boardPicker;
let opener = null;
let gridPaused = false;
let detailPaused = false;
const cards = new Map(); // preset id -> its list item
const sections = new Map(); // kind -> { el, count }

const el = (tag, attrs = {}, ...kids) => {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') n.className = v;
    else if (k === 'text') n.textContent = v;
    else n.setAttribute(k, v);
  }
  n.append(...kids);
  return n;
};

const slug = (id) => id.split('/').pop();
const cap = (s) => (s ? s[0].toUpperCase() + s.slice(1) : '');
const byId = (id) => index.presets.find((p) => p.id === id);
// Paused (or reduced motion): the board rests on its picture at 1.1 s; playing starts at 0.
const startAt = () => (detailPaused ? STILL_AT : 0);

function matches(p) {
  if (state.kind !== 'all' && p.kind !== state.kind) return false;
  for (const t of state.tags) if (!p.tags.includes(t)) return false;
  const q = state.q.trim().toLowerCase();
  if (!q) return true;
  return [p.name, p.author, p.description, ...p.tags].join(' ').toLowerCase().includes(q);
}

// ---- the toolbar ------------------------------------------------------------------------------------------------
function renderTags() {
  const box = $('#tag-filter');
  const all = [...new Set(index.presets.flatMap((p) => p.tags))].sort();
  box.replaceChildren(...all.map((t) => {
    const b = el('button', { type: 'button', class: 'tag', 'aria-pressed': String(state.tags.has(t)), text: t });
    b.addEventListener('click', () => {
      if (state.tags.has(t)) state.tags.delete(t);
      else state.tags.add(t);
      renderTags();
      renderGrid();
    });
    return b;
  }));
}

// ---- the grid ---------------------------------------------------------------------------------------------------
function card(p) {
  const canvas = el('canvas', { 'aria-hidden': 'true' });
  const btn = el('button', { type: 'button', class: 'pcard__btn', 'aria-haspopup': 'dialog' },
    el('span', { class: 'pcard__board' }, canvas, el('span', { class: 'pcard__hint', 'aria-hidden': 'true', text: 'Press keys' })),
    el('span', { class: 'pcard__text' }, el('b', { text: p.name }), el('small', { text: `by ${p.author || 'unknown'}` })),
    el('span', { class: 'pcard__meta' }, el('span', { class: 'pcard__kind', text: cap(p.kind) }), ...p.tags.map((t) => el('span', { text: t }))));
  btn.addEventListener('click', () => openDetail(p.id, true, btn));
  const li = el('li', { class: 'pcard', 'data-id': p.id }, btn);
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
    const hid = `pr-sec-${kind}`;
    const sec = el('section', { class: 'pr-sec', 'aria-labelledby': hid }, el('h2', { class: 'pr-sec__h', id: hid }, el('b', { text: title, style: 'font-weight:inherit' }), count), el('ul', { class: 'pr-cards' }, ...items.map(card)));
    sections.set(kind, { el: sec, count });
    nodes.push(sec);
  }
  $('#pr-grid').replaceChildren(...nodes);
}

function renderGrid() {
  const shown = { profile: 0, effect: 0 };
  for (const p of index.presets) {
    const show = matches(p);
    cards.get(p.id).hidden = !show;
    if (show) shown[p.kind]++;
  }
  for (const [kind, s] of sections) {
    s.el.hidden = shown[kind] === 0;
    s.count.textContent = String(shown[kind]);
  }
  const total = shown.profile + shown.effect;
  $('#pr-empty').hidden = total > 0;
  $('#pr-count').textContent = `${total} of ${index.presets.length} presets`;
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

async function useBoard(id) {
  const tok = ++boardToken;
  const showBoardError = (msg) => {
    const box = $('#pr-board-error');
    box.textContent = msg;
    box.hidden = !msg;
  };
  try {
    const [{ layout, text }, source] = await Promise.all([loadLayout(id), sourceText(byId(state.id), id)]);
    if (tok !== boardToken) return;
    state.layoutId = id;
    showBoardError('');
    hub.setLayout(layout, text);
    if (player) {
      player.setLayout(layout, text);
      if (state.text) player.setPreset(state.text, startAt(), source);
    }
  } catch {
    if (tok !== boardToken) return;
    boardPicker.setValue(state.layoutId); // the grid is still on the board before
    showBoardError('That board could not be loaded. The grid stays on the one before.');
  }
}

// ---- the detail dialog ------------------------------------------------------------------------------------------
// `push`: a new history entry (Back closes the detail); else the entry is replaced.
function setHash(id, push = false) {
  const h = id ? `#${id}` : '';
  if (location.hash === h) return;
  const url = `${location.pathname}${location.search}${h}`;
  if (push) {
    history.pushState(null, '', url);
    pushed = true;
  } else {
    history.replaceState(null, '', url);
  }
}

function showError(msg) {
  const box = $('#pr-error');
  box.textContent = msg || '';
  box.hidden = !msg;
}

function setPausedUi(paused) {
  const b = $('#pr-pause');
  b.setAttribute('aria-pressed', String(paused));
  b.dataset.state = paused ? 'paused' : 'playing';
  b.setAttribute('aria-label', paused ? 'Play the keyboard animation' : 'Pause the keyboard animation');
}

async function ensurePlayer() {
  if (player) return;
  const { layout, text } = await loadLayout(state.layoutId);
  const canvas = $('#pr-board');
  player = createPlayer({
    engine, canvas, layout, layoutText: text, ghost: true, margin: canvas.clientWidth < 600 ? 14 : 44,
    onFrame: (rgb, dt) => ambient.push(rgb, player.playing ? dt : 400),
  });
  detailPaused = reducedMotion() || player.board.kind !== 'gl';
  setPausedUi(detailPaused);
}

async function openDetail(id, push, from) {
  const p = byId(id);
  if (!p) return;
  const token = ++openToken;
  state.id = id;
  if (from) opener = from;
  const dlg = $('#pr-dialog');
  if (push) setHash(id, !dlg.open);
  showError('');
  if (!dlg.open) {
    dlg.showModal();
    hub.suspend(true);
  }
  let text = '';
  let data = null;
  let error = '';
  try {
    text = await presetText(index.base, id);
    error = engine.validate(text) || '';
    if (!error) data = JSON.parse(text);
  } catch {
    error = 'This preset could not be loaded. Try again later.';
  }
  if (token !== openToken || !dlg.open) return;
  await ensurePlayer();
  if (token !== openToken || !dlg.open) return;
  ambient.focus($('.pr-stage'));
  const source = error ? null : await sourceText(p, state.layoutId);
  if (token !== openToken || !dlg.open) return;
  if (!error) {
    try {
      player.setPreset(text, startAt(), source);
    } catch (e) {
      error = e.message;
    }
  }
  if (error) {
    // Nothing of a rejected file is shown: a blank board, the reason, and the index's own words.
    text = '';
    data = null;
    player.setPreset('', startAt());
    showError(error);
  }
  if (!detailPaused) player.play();
  state.text = text;
  fillDetail(p, data, text);
}

function closeCleanup() {
  if ($('#pr-dialog').open) return; // closed and opened again before this event ran: the new detail owns the state
  openToken++;
  state.id = null;
  state.text = '';
  if (player) {
    player.pause();
    player.setPreset('', 0); // gives the large preview back
  }
  document.title = 'Presets: lighting profiles and effects for led-setter';
  if (downloadUrl) URL.revokeObjectURL(downloadUrl);
  downloadUrl = '';
  const wasPushed = pushed;
  pushed = false;
  if (wasPushed && location.hash) history.back(); // the entry the open pushed: Back and close are the same step
  else setHash('');
  hub.suspend(false);
  const back = opener && opener.isConnected ? opener : null;
  opener = null;
  if (back) back.focus();
}

function fillDetail(p, data, text) {
  $('#pr-name').textContent = p.name;
  $('#pr-by').textContent = `by ${p.author || 'unknown'} · ${p.kind === 'profile' ? 'Profile' : 'Effect'}`;
  $('#pr-desc').textContent = p.description;
  $('#pr-tags').replaceChildren(...p.tags.map((t) => el('li', { text: t })));
  const layers = data && Array.isArray(data.layers) ? data.layers.filter((l) => l && typeof l === 'object') : [];
  $('#pr-layers').replaceChildren(...layers.map((l, i) => {
    const name = typeof l.name === 'string' ? l.name : '';
    const type = l.effect && typeof l.effect.type === 'string' ? l.effect.type : '';
    const sw = el('span', { class: 'pr-sw' });
    sw.style.background = swatch(l.effect);
    return el('li', {}, sw,
      el('b', { text: name || cap(type) || `Layer ${i + 1}` }),
      el('small', { text: name && type ? type : `layer ${i + 1}` }));
  }));
  $('#pr-layers-h').hidden = !layers.length;
  $('#pr-hint').textContent = text && player && player.reactive ? 'This preset reacts to key presses. Press keys on your keyboard.' : '';
  if (downloadUrl) URL.revokeObjectURL(downloadUrl);
  downloadUrl = text ? URL.createObjectURL(new Blob([text], { type: 'application/json' })) : '';
  const a = $('#pr-download');
  a.hidden = !text;
  if (text) {
    a.href = downloadUrl;
    a.download = `${slug(p.id)}.json`;
  }
  document.title = `${p.name}: presets for led-setter`;
}

// A colour or a gradient of the effect's own colours; only `#rrggbb` text gets through.
function swatch(effect) {
  const e = effect && typeof effect === 'object' ? effect : {};
  const raw = Array.isArray(e.colors) ? e.colors : e.keys && typeof e.keys === 'object' ? Object.values(e.keys) : [];
  const list = [...new Set(raw.filter((c) => typeof c === 'string' && HEX_COLOR.test(c)))].slice(0, 4);
  if (!list.length) list.push('#60b6fa');
  return list.length === 1 ? list[0] : `linear-gradient(90deg, ${list.join(', ')})`;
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
  startFluid($('#ground-canvas'));
  step('fluid');
  let layoutList;
  [engine, index, layoutList] = await Promise.all([engineReady(), loadPresetIndex(), loadLayoutList()]);
  step('data');
  const first = await loadLayout(DEFAULT_LAYOUT);
  step('layout');
  gridPaused = reducedMotion();
  boards = new Set(layoutList.map((l) => l.id));
  hub = createCardHub({ engine, base: index.base, layout: first.layout, layoutText: first.text, paused: gridPaused, source: (id) => sourceText(byId(id), state.layoutId) });

  boardPicker = createListbox({
    root: $('#pr-lb'),
    label: 'Preview on',
    groups: groupLayouts(layoutList).map((g) => ({ key: g.key, title: g.title, items: g.layouts.map((l) => ({ id: l.id, label: l.name || l.id })) })),
    value: DEFAULT_LAYOUT,
    onChange: useBoard,
  });
  boardPicker.button.id = 'pr-layout';

  $('#pr-search').addEventListener('input', (e) => { state.q = e.target.value; renderGrid(); });
  for (const r of document.querySelectorAll('input[name="kind"]')) {
    r.addEventListener('change', () => { state.kind = r.value; renderGrid(); });
  }
  const gp = $('#pr-grid-pause');
  const paintGridPause = () => {
    gp.setAttribute('aria-pressed', String(gridPaused));
    gp.dataset.state = gridPaused ? 'paused' : 'playing';
    gp.setAttribute('aria-label', gridPaused ? 'Play all card animations' : 'Pause all card animations');
  };
  paintGridPause();
  gp.addEventListener('click', () => {
    gridPaused = !gridPaused;
    paintGridPause();
    hub.setPaused(gridPaused);
  });
  $('#pr-pause').addEventListener('click', () => {
    const paused = $('#pr-pause').getAttribute('aria-pressed') !== 'true';
    detailPaused = paused;
    setPausedUi(paused);
    if (!player) return;
    if (paused) { player.pause(); player.showAt(STILL_AT); } else player.play();
  });
  $('#pr-close').addEventListener('click', () => $('#pr-dialog').close());
  const dlg = $('#pr-dialog');
  dlg.addEventListener('close', closeCleanup);
  dlg.addEventListener('click', (e) => { if (e.target === dlg) dlg.close(); }); // a click on the backdrop
  $('#pr-share').href = SHARE_URL;

  buildGrid();
  step('grid');
  renderTags();
  renderGrid();
  step('rendered');
  $('#pr-loading').hidden = true;
  $('#pr-tool').hidden = false;
  step('shown');
  const id = fromHash();
  if (id) await openDetail(id, false, cards.get(id).querySelector('button'));
  window.addEventListener('hashchange', () => {
    const next = fromHash();
    if (next && next !== state.id) openDetail(next, false);
    else if (!next && dlg.open && !location.hash) dlg.close();
  });
}

main().catch((e) => {
  step(`failed: ${e && e.message ? e.message : e}`);
  console.warn(e);
  $('#pr-loading').textContent = 'The presets could not be loaded. Reload the page to try again.';
});
