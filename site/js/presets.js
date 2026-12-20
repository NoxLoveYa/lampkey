// The presets page: a filterable list with small thumbnails, and one large animated keyboard for the selected preset.

import { engineReady, loadPresetIndex, presetText, loadLayoutList, loadLayout, DEFAULT_LAYOUT, PRESET_ID, HEX_COLOR } from './data.js';
import { createPlayer, reducedMotion } from './player.js';
import { createBoard2D } from './board-2d.js';

const $ = (s, r = document) => r.querySelector(s);
const STILL_AT = 1100;
const THUMB_LAYOUT = 'wooting/60he-ansi';
const SHARE_URL = 'https://github.com/NoxLoveYa/led-setter/blob/main/presets/README.md';
const GROUPS = [['profile', 'Profiles'], ['effect', 'Effects']];

const state = { q: '', kind: 'all', tags: new Set(), id: null, text: '', layoutId: null, userLayout: false };
let engine;
let index;
let layoutList = [];
let player;
let downloadUrl = '';
let selectToken = 0;
const rows = new Map(); // preset id -> its list item
const groups = new Map(); // kind -> { li, count }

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
const startAt = () => (player && !player.playing ? STILL_AT : 0);

function matches(p) {
  if (state.kind !== 'all' && p.kind !== state.kind) return false;
  for (const t of state.tags) if (!p.tags.includes(t)) return false;
  const q = state.q.trim().toLowerCase();
  if (!q) return true;
  return [p.name, p.author, p.description, ...p.tags].join(' ').toLowerCase().includes(q);
}

// ---- thumbnails: the index's frame, else the preset's frame at 1.1 s, on a small flat board -----------------------
const thumbObserver = new IntersectionObserver((entries) => {
  for (const e of entries) {
    if (!e.isIntersecting) continue;
    thumbObserver.unobserve(e.target);
    drawThumb(e.target, byId(e.target.dataset.id)).catch(() => {});
  }
}, { rootMargin: '120px' });

// `frame` is one rrggbb per key of the preset's layout; null when it does not fit the layout.
function frameRgb(frame, layout) {
  if (frame.length !== layout.keys.length * 6) return null;
  const rgb = new Uint8Array(layout.keys.length * 3);
  for (let i = 0; i < rgb.length; i++) rgb[i] = parseInt(frame.slice(i * 2, i * 2 + 2), 16);
  return rgb;
}

async function drawThumb(canvas, p) {
  const look = { pad: 0.3, margin: 3, background: '#04060d' };
  if (p.frame) {
    try {
      const { layout } = await loadLayout(p.layout || DEFAULT_LAYOUT);
      const rgb = frameRgb(p.frame, layout);
      if (rgb) {
        createBoard2D(canvas, layout, look).draw(rgb, null);
        return;
      }
    } catch { /* render it instead */ }
  }
  const [{ layout, text }, preset] = await Promise.all([loadLayout(THUMB_LAYOUT), presetText(index.base, p.id)]);
  const pv = engine.preview(preset, text);
  try {
    createBoard2D(canvas, layout, look).draw(pv.render(STILL_AT), null);
  } finally {
    pv.free();
  }
}

// ---- the list ---------------------------------------------------------------------------------------------------
function renderTags() {
  const box = $('#tag-filter');
  const all = [...new Set(index.presets.flatMap((p) => p.tags))].sort();
  box.replaceChildren(...all.map((t) => {
    const b = el('button', { type: 'button', class: 'tag', 'aria-pressed': String(state.tags.has(t)), text: t });
    b.addEventListener('click', () => {
      if (state.tags.has(t)) state.tags.delete(t);
      else state.tags.add(t);
      renderTags();
      renderList();
    });
    return b;
  }));
}

function row(p) {
  const canvas = el('canvas', { 'aria-hidden': 'true', width: '152', height: '88', 'data-id': p.id });
  const b = el('button', { type: 'button', class: 'pr-row', 'data-id': p.id, 'aria-pressed': String(p.id === state.id) },
    el('span', { class: 'pr-thumb' }, canvas),
    el('span', { class: 'pr-text' }, el('b', { text: p.name }), el('small', { text: `${p.author || 'Unknown'}${p.tags.length ? ' · ' + p.tags.join(', ') : ''}` })));
  b.addEventListener('click', () => select(p.id, true));
  thumbObserver.observe(canvas);
  const li = el('li', {}, b);
  rows.set(p.id, li);
  return li;
}

// Every row is built once; a search or a filter only hides rows.
function buildList() {
  const nodes = [];
  for (const [kind, title] of GROUPS) {
    const items = index.presets.filter((p) => p.kind === kind);
    if (!items.length) continue;
    const count = el('span');
    const li = el('li', { class: 'pr-group', role: 'presentation' }, el('b', { text: title }), count);
    groups.set(kind, { li, count });
    nodes.push(li, ...items.map(row));
  }
  $('#pr-list').replaceChildren(...nodes);
}

function renderList() {
  const shown = { profile: 0, effect: 0 };
  for (const p of index.presets) {
    const show = matches(p);
    rows.get(p.id).hidden = !show;
    if (show) shown[p.kind]++;
  }
  for (const [kind, g] of groups) {
    g.li.hidden = shown[kind] === 0;
    g.count.textContent = String(shown[kind]);
  }
  const total = shown.profile + shown.effect;
  $('#pr-empty').hidden = total > 0;
  $('#pr-count').textContent = `${total} of ${index.presets.length} presets`;
}

// ---- the selected preset ----------------------------------------------------------------------------------------
function setHash(id) {
  const h = `#${id}`;
  if (location.hash !== h) history.replaceState(null, '', h);
}

function markSelected() {
  for (const b of document.querySelectorAll('.pr-row')) b.setAttribute('aria-pressed', String(b.dataset.id === state.id));
}

function showError(msg) {
  const box = $('#pr-error');
  box.textContent = msg || '';
  box.hidden = !msg;
}

async function select(id, push) {
  const p = byId(id);
  if (!p) return;
  const token = ++selectToken;
  state.id = id;
  markSelected();
  if (push) setHash(id);
  showError('');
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
  if (token !== selectToken) return;
  const own = data && data.layout && data.layout.id;
  const wanted = state.userLayout ? state.layoutId : (layoutList.some((l) => l.id === own) ? own : DEFAULT_LAYOUT);
  await useLayout(wanted);
  if (token !== selectToken) return;
  $('#pr-layout').value = state.layoutId;
  if (!error) {
    try {
      player.setPreset(text, startAt());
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
  state.text = text;
  fillDetail(p, data, text);
}

async function useLayout(id) {
  if (state.layoutId === id && player) return;
  const { layout, text } = await loadLayout(id);
  state.layoutId = id;
  if (!player) {
    player = createPlayer({ engine, canvas: $('#pr-board'), layout, layoutText: text, ghost: true, margin: 40, pad: 0.55, lift: 0 });
    if (reducedMotion() || player.board.kind !== 'gl') $('#pr-pause').click();
    else player.play();
    return;
  }
  player.setLayout(layout, text);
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

async function main() {
  [engine, index, layoutList] = await Promise.all([engineReady(), loadPresetIndex(), loadLayoutList()]);
  const sel = $('#pr-layout');
  sel.replaceChildren(...layoutList.map((l) => el('option', { value: l.id, text: l.name || l.id })));
  sel.addEventListener('change', async () => {
    state.userLayout = true;
    try {
      await useLayout(sel.value);
      if (state.text) {
        player.setPreset(state.text, startAt());
        showError('');
      }
    } catch (e) {
      showError(e.message);
    }
  });
  $('#pr-search').addEventListener('input', (e) => { state.q = e.target.value; renderList(); });
  for (const r of document.querySelectorAll('input[name="kind"]')) {
    r.addEventListener('change', () => { state.kind = r.value; renderList(); });
  }
  $('#pr-pause').addEventListener('click', () => {
    const paused = $('#pr-pause').getAttribute('aria-pressed') !== 'true';
    $('#pr-pause').setAttribute('aria-pressed', String(paused));
    $('#pr-pause').dataset.state = paused ? 'paused' : 'playing';
    $('#pr-pause').setAttribute('aria-label', paused ? 'Play the keyboard animation' : 'Pause the keyboard animation');
    if (!player) return;
    if (paused) { player.pause(); player.showAt(STILL_AT); } else player.play();
  });
  $('#pr-share').href = SHARE_URL;
  buildList();
  renderTags();
  renderList();
  $('#pr-loading').hidden = true;
  $('#pr-tool').hidden = false;
  const first = fromHash() || (index.presets.find(matches) || index.presets[0]).id;
  await select(first, false);
  window.addEventListener('hashchange', () => { const id = fromHash(); if (id && id !== state.id) select(id, false); });
}

main().catch((e) => {
  console.warn(e);
  $('#pr-loading').textContent = 'The presets could not be loaded. Reload the page to try again.';
});
