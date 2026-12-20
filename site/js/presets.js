// The presets page: a filterable list with small thumbnails, and one large animated keyboard for the selected preset.

import { engineReady, loadPresetIndex, presetText, loadLayoutList, loadLayout, DEFAULT_LAYOUT } from './data.js';
import { createPlayer, reducedMotion } from './player.js';
import { createBoard2D } from './board-2d.js';

const $ = (s, r = document) => r.querySelector(s);
const STILL_AT = 1100;
const THUMB_LAYOUT = 'wooting/60he-ansi';
const SHARE_URL = 'https://github.com/NoxLoveYa/led-setter/blob/main/presets/README.md';
const GROUPS = [['profile', 'Profiles'], ['effect', 'Effects']];

const state = { q: '', kind: 'all', tags: new Set(), id: null, layoutId: null, userLayout: false };
let engine;
let index;
let layoutList = [];
let player;
let downloadUrl = '';
let selectToken = 0;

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

function matches(p) {
  if (state.kind !== 'all' && p.kind !== state.kind) return false;
  for (const t of state.tags) if (!(p.tags || []).includes(t)) return false;
  const q = state.q.trim().toLowerCase();
  if (!q) return true;
  return [p.name, p.author, p.description, ...(p.tags || [])].join(' ').toLowerCase().includes(q);
}

// ---- thumbnails: the preset's frame at 1.1 s on a small flat board -------------------------------------------
const thumbObserver = new IntersectionObserver((entries) => {
  for (const e of entries) {
    if (!e.isIntersecting) continue;
    thumbObserver.unobserve(e.target);
    drawThumb(e.target).catch(() => {});
  }
}, { rootMargin: '120px' });

async function drawThumb(canvas) {
  const p = byId(canvas.dataset.id);
  const [{ layout, text }, preset] = await Promise.all([loadLayout(THUMB_LAYOUT), presetText(index.base, p.id)]);
  const pv = engine.preview(preset, text);
  try {
    const board = createBoard2D(canvas, layout, { pad: 0.3, margin: 3, background: '#04060d' });
    board.draw(pv.render(STILL_AT), null);
  } finally {
    pv.free();
  }
}

// ---- the list ---------------------------------------------------------------------------------------------------
function renderTags() {
  const box = $('#tag-filter');
  const all = [...new Set(index.presets.flatMap((p) => p.tags || []))].sort();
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
    el('span', { class: 'pr-text' }, el('b', { text: p.name }), el('small', { text: `${p.author || 'Unknown'}${p.tags && p.tags.length ? ' · ' + p.tags.join(', ') : ''}` })));
  b.addEventListener('click', () => select(p.id, true));
  thumbObserver.observe(canvas);
  return el('li', {}, b);
}

function renderList() {
  const list = $('#pr-list');
  const shown = index.presets.filter(matches);
  const frag = [];
  for (const [kind, title] of GROUPS) {
    const items = shown.filter((p) => p.kind === kind);
    if (!items.length) continue;
    frag.push(el('li', { class: 'pr-group', role: 'presentation' }, el('b', { text: title }), el('span', { text: String(items.length) })));
    frag.push(...items.map(row));
  }
  list.replaceChildren(...frag);
  $('#pr-empty').hidden = shown.length > 0;
  $('#pr-count').textContent = `${shown.length} of ${index.presets.length} presets`;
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
  const text = await presetText(index.base, id);
  if (token !== selectToken) return;
  let data = null;
  try { data = JSON.parse(text); } catch { /* the engine reports it below */ }
  const own = data && data.layout && data.layout.id;
  const wanted = state.userLayout ? state.layoutId : (layoutList.some((l) => l.id === own) ? own : DEFAULT_LAYOUT);
  await useLayout(wanted, false);
  if (token !== selectToken) return;
  $('#pr-layout').value = state.layoutId;
  try {
    player.setPreset(text, reducedMotion() ? STILL_AT : 0);
  } catch (e) {
    showError(e.message);
  }
  if (reducedMotion()) player.showAt(STILL_AT);
  fillDetail(p, data, text);
}

async function useLayout(id, repaint) {
  if (state.layoutId === id && player) return;
  const { layout, text } = await loadLayout(id);
  state.layoutId = id;
  if (!player) {
    player = createPlayer({ engine, canvas: $('#pr-board'), layout, layoutText: text, ghost: true, margin: 40, pad: 0.55, lift: 0 });
    if (reducedMotion() || player.board.kind !== 'gl') $('#pr-pause').click();
    else player.play();
    return;
  }
  const wasReactive = player.reactive;
  player.setLayout(layout, text);
  if (repaint && !wasReactive) { /* setLayout repaints a paused board */ }
}

function fillDetail(p, data, text) {
  $('#pr-name').textContent = p.name;
  $('#pr-by').textContent = `by ${p.author || 'unknown'} · ${p.kind === 'profile' ? 'Profile' : 'Effect'}`;
  $('#pr-desc').textContent = p.description || '';
  $('#pr-tags').replaceChildren(...(p.tags || []).map((t) => el('li', { text: t })));
  const layers = data && Array.isArray(data.layers) ? data.layers : [];
  $('#pr-layers').replaceChildren(...layers.map((l, i) => el('li', {},
    el('span', { class: 'pr-sw', style: `background:${swatch(l.effect)}` }),
    el('b', { text: l.name || cap(l.effect && l.effect.type) || `Layer ${i + 1}` }),
    el('small', { text: l.name && l.effect && l.effect.type ? l.effect.type : `layer ${i + 1}` }))));
  $('#pr-layers-h').hidden = !layers.length;
  $('#pr-hint').textContent = player && player.reactive ? 'This preset reacts to key presses. Press keys on your keyboard.' : '';
  if (downloadUrl) URL.revokeObjectURL(downloadUrl);
  downloadUrl = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const a = $('#pr-download');
  a.href = downloadUrl;
  a.download = `${slug(p.id)}.json`;
  document.title = `${p.name}: presets for led-setter`;
}

function swatch(effect) {
  const colors = effect && (effect.colors || (effect.keys && Object.values(effect.keys)));
  const list = colors && colors.length ? [...new Set(colors)].slice(0, 4) : ['#60b6fa'];
  return list.length === 1 ? list[0] : `linear-gradient(90deg, ${list.join(', ')})`;
}

// ---- wiring -----------------------------------------------------------------------------------------------------
function fromHash() {
  const id = decodeURIComponent(location.hash.slice(1));
  return byId(id) ? id : null;
}

async function main() {
  [engine, index, layoutList] = await Promise.all([engineReady(), loadPresetIndex(), loadLayoutList()]);
  const sel = $('#pr-layout');
  sel.replaceChildren(...layoutList.map((l) => el('option', { value: l.id, text: l.name || l.id })));
  sel.addEventListener('change', async () => {
    state.userLayout = true;
    await useLayout(sel.value, true);
    if (state.id) {
      const text = await presetText(index.base, state.id);
      try { player.setPreset(text, 0); showError(''); } catch (e) { showError(e.message); }
      if (reducedMotion()) player.showAt(STILL_AT);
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
