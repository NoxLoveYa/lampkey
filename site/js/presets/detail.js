// One preset on a large keyboard, in a dialog over the whole page. The open preset is the page's hash: the first one opened
// is a new history entry (marked in its state), so Back closes it. A preset file is untrusted: what is shown of it goes
// through `textContent`, and a colour only as `#rrggbb`.

import { HEX_COLOR, presetText } from '../data.js';
import { createStage } from '../scene/stage.js';

const $ = (s) => document.querySelector(s);
const TITLE = document.title;
const MOST_COLOURS = 12;

const el = (tag, className, ...kids) => {
  const n = document.createElement(tag);
  if (className) n.className = className;
  n.append(...kids);
  return n;
};
const capital = (s) => (s ? s[0].toUpperCase() + s.slice(1) : '');

/** The colours an effect names, each once. */
function coloursOf(effect) {
  const e = effect && typeof effect === 'object' ? effect : {};
  const raw = Array.isArray(e.colors) ? e.colors : e.keys && typeof e.keys === 'object' ? Object.values(e.keys) : [];
  return [...new Set(raw.filter((c) => typeof c === 'string' && HEX_COLOR.test(c)).map((c) => c.toLowerCase()))];
}

const swatch = (colour) => {
  const n = el('i', 'detail__colour');
  n.style.background = colour;
  return n;
};

/**
 * boardId(): the layout the page previews on. source(preset, layoutId): the layout file the preset was made on, or null.
 * onOpen / onClose: the page behind stops and goes on.
 */
export function createDetail({ engine, index, boardId, source, onOpen, onClose }) {
  const dialog = $('#pr-dialog');
  let stage = null;
  let making = null; // the stage on its way: two opens must not make two on one canvas
  let id = null; // the open preset
  let text = ''; // its file, '' when it was refused
  let token = 0; // the latest open: an older one that finishes later is dropped
  let opener = null;
  let downloadUrl = '';

  function setHash(next, push = false) {
    const h = next ? `#${next}` : '';
    if (location.hash === h) return;
    const url = `${location.pathname}${location.search}${h}`;
    // `detail` marks the entry pushed over the grid: from there, and only from there, closing is Back
    if (push) history.pushState({ detail: true }, '', url);
    else history.replaceState(next ? history.state : null, '', url);
  }

  function showError(message) {
    $('#pr-error').textContent = message;
    $('#pr-error').hidden = !message;
  }

  function play(file, from) {
    stage.player.pause();
    stage.player.setPreset(file, 0, from);
    stage.player.showStill();
    stage.follow();
  }

  function makeStage() {
    making ??= createStage({
      engine, canvas: $('#pr-board'), layoutId: boardId(), ghost: true, release: false, lamps: 0.42, sway: 4, travel: 0,
      view: (narrow) => (narrow
        ? { yaw: -10, pitch: 50, fov: 26, fit: 0.93, anchor: [0, 0] }
        : { yaw: -13, pitch: 48, fov: 26, fit: 0.84, maxH: 0.78, anchor: [0, 0] }),
    }).then((s) => { stage = s; }).catch((e) => {
      making = null; // the next open tries again
      throw e;
    });
    return making;
  }

  // `data`: the parsed file, or null while it is on its way or when it is refused: then the index alone speaks.
  function fill(p, data) {
    $('#pr-name').textContent = p.name;
    $('#pr-by').textContent = `${capital(p.kind)} by ${p.author || 'unknown'}`;
    $('#pr-desc').textContent = p.description;
    $('#pr-tags').replaceChildren(...p.tags.map((t) => el('li', '', t)));
    $('#pr-hint').hidden = !(text && stage?.player.reactive);

    const layers = data && Array.isArray(data.layers) ? data.layers.filter((l) => l && typeof l === 'object') : [];
    $('#pr-layers').replaceChildren(...layers.map((l, i) => {
      const type = l.effect && typeof l.effect.type === 'string' ? capital(l.effect.type) : '';
      const name = typeof l.name === 'string' ? l.name : '';
      const opacity = typeof l.opacity === 'number' && l.opacity < 1 ? `${Math.round(l.opacity * 100)}% opacity` : '';
      return el('li', '',
        el('span', 'detail__colours', ...coloursOf(l.effect).slice(0, 5).map(swatch)),
        el('b', '', name || type || `Layer ${i + 1}`),
        el('small', '', [name ? type : '', opacity].filter(Boolean).join(', ')));
    }));
    const colours = [...new Set(layers.flatMap((l) => coloursOf(l.effect)))].slice(0, MOST_COLOURS);
    $('#pr-colours').replaceChildren(...colours.map((c) => el('li', '', swatch(c), c)));
    $('#pr-layers').parentElement.hidden = !layers.length;
    $('#pr-colours').parentElement.hidden = !colours.length;

    if (downloadUrl) URL.revokeObjectURL(downloadUrl);
    downloadUrl = text ? URL.createObjectURL(new Blob([text], { type: 'application/json' })) : '';
    const file = `${p.id.split('/').pop()}.json`;
    const a = $('#pr-download');
    a.hidden = !text;
    a.href = downloadUrl || '#';
    a.download = file;
    $('#pr-file').textContent = text ? `${file}, ${(new Blob([text]).size / 1024).toFixed(1)} KB` : '';
    document.title = `${p.name}: presets for led-setter`;
  }

  async function open(next, push, from = null) {
    const p = index.presets.find((e) => e.id === next);
    if (!p) return;
    const mine = ++token;
    const dropped = () => mine !== token || !dialog.open;
    id = next;
    if (from) opener = from;
    if (push) setHash(next, !dialog.open);
    showError('');
    if (!dialog.open) {
      dialog.showModal();
      onOpen();
    }
    // nothing of the preset before stays while this one's file is on its way
    text = '';
    stage?.player.setPreset('', 0);
    fill(p, null);
    let file = '';
    let data = null;
    let error = '';
    try {
      file = await presetText(index.base, next);
      error = engine.validate(file) || '';
      if (!error) data = JSON.parse(file);
    } catch {
      error = 'This preset could not be loaded. Try again later.';
    }
    if (dropped()) return;
    let madeOn = null;
    try {
      [, madeOn] = await Promise.all([makeStage(), error ? null : source(p, boardId())]);
    } catch (e) {
      console.warn(e);
      if (!dropped()) showError('The keyboard could not be shown. Reload the page to try again.');
      return;
    }
    if (dropped()) return;
    if (!error) {
      try {
        play(file, madeOn);
      } catch (e) {
        error = e.message;
      }
    }
    if (error) {
      // Nothing of a rejected file is shown: a blank board, the reason, and the index's own words.
      file = '';
      data = null;
      stage.player.setPreset('', 0);
      showError(error);
    }
    text = file;
    fill(p, data);
    dialog.scrollTop = 0;
    onOpen();
  }

  dialog.addEventListener('close', () => {
    // Open again: the new detail owns the state. No `id`: this close was handled already (the event comes a frame late, so two
    // closes can wait at once, and each would go Back).
    if (dialog.open || id === null) return;
    token++;
    id = null;
    text = '';
    if (stage) {
      stage.player.pause();
      stage.player.setPreset('', 0); // gives the large preview back
    }
    document.title = TITLE;
    if (downloadUrl) URL.revokeObjectURL(downloadUrl);
    downloadUrl = '';
    if (history.state?.detail && location.hash) history.back(); // the entry the open pushed: Back and close are the same step
    else setHash('');
    onClose();
    const back = opener && opener.isConnected ? opener : null;
    opener = null;
    if (back) back.focus({ preventScroll: true });
  });
  $('#pr-close').addEventListener('click', () => dialog.close());

  return {
    get id() { return id; },
    open,
    close() { if (dialog.open) dialog.close(); },
    setLayout(layout, layoutText, madeOn) {
      if (!stage) return;
      stage.player.setLayout(layout, layoutText);
      if (text) play(text, madeOn);
    },
  };
}
