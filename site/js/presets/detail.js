// One preset on a large keyboard, in a dialog over the whole page. The open preset is the page's hash: the first one opened
// is a new history entry (marked in its state), so Back closes it. A preset file is untrusted: what is shown of it goes
// through `textContent`, and a colour only as `#rrggbb`.

import { HEX_COLOR, presetText } from '../data.js';

const $ = (s) => document.querySelector(s);
const MOST_COLOURS = 12;

const el = (tag, className, ...kids) => {
  const n = document.createElement(tag);
  if (className) n.className = className;
  n.append(...kids);
  return n;
};
/** An id of a file in words: `cut_out` is "Cut out". */
const words = (id) => (typeof id === 'string' && id ? id[0].toUpperCase() + id.slice(1).replaceAll('_', ' ') : '');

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
 * stage(): the site's keyboard, on its way (scene/stage.js). board(): { layout, text } the page previews on.
 * source(preset, layoutId): the layout file the preset was made on, or null. title: the page's own.
 * onOpen / onClose: the page behind stops and goes on.
 */
export function createDetail({ engine, index, stage, board, source, title, onOpen, onClose }) {
  const dialog = $('#pr-dialog');
  let onStage = null; // the site's keyboard, once it is there
  let scene = null; // its scene here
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

  function play(file, madeOn) {
    scene.set(file, madeOn);
    scene.restart();
  }

  async function takeStage() {
    onStage ??= await stage();
    scene ??= onStage.scene({
      slot: $('.detail__stage'), inside: dialog, ghost: true, sway: 4,
      view: (narrow) => (narrow
        ? { yaw: -10, pitch: 50, fov: 26, fit: 0.93, anchor: [0, 0] }
        : { yaw: -13, pitch: 48, fov: 26, fit: 0.84, maxH: 0.78, anchor: [0, 0] }),
    });
  }

  // `data`: the parsed file, or null while it is on its way or when it is refused: then the index alone speaks.
  function fill(p, data) {
    $('#pr-name').textContent = p.name;
    $('#pr-by').textContent = `By ${p.author || 'unknown'}`;
    $('#pr-desc').textContent = p.description;
    $('#pr-tags').replaceChildren(...p.tags.map((t) => el('li', '', t)));
    $('#pr-hint').hidden = !(text && onStage?.player.reactive);

    const layers = data && Array.isArray(data.layers) ? data.layers.filter((l) => l && typeof l === 'object') : [];
    $('#pr-layers').replaceChildren(...layers.map((l, i) => {
      const { effect = '', role = '' } = p.layers[i] ?? {};
      const name = typeof l.name === 'string' ? l.name : '';
      const strength = typeof l.opacity === 'number' && l.opacity < 1 ? `strength ${Math.round(l.opacity * 100)}%` : '';
      const mix = l.blend && l.blend !== 'blend' ? `mix ${words(l.blend)}` : '';
      return el('li', '',
        el('span', 'detail__colours', ...coloursOf(l.effect).slice(0, 5).map(swatch)),
        el('b', '', name || effect || `Layer ${i + 1}`),
        el('small', '', [words(role), name === effect ? '' : name && effect, strength, mix].filter(Boolean).join(', ')));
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
    document.title = `${p.name}: presets for Lampkey`;
  }

  // `from`: the button that opened it; `origin`: where the preset's board stands on the page.
  async function open(next, push, from = null, origin = null) {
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
    if (scene) scene.set('');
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
    let on = null;
    try {
      on = await board();
      [, madeOn] = await Promise.all([takeStage(), error ? null : source(p, on.layout.id)]);
    } catch (e) {
      console.warn(e);
      if (dropped()) return;
      // no keyboard, but the file is read and checked: its facts and the download need none
      text = error ? '' : file;
      fill(p, error ? null : data);
      showError(error || 'The keyboard could not be shown. Reload the page to try again.');
      return;
    }
    if (dropped()) return;
    if (!scene.shown) {
      scene.useBoard(on);
      if (origin) onStage.restAt(origin);
      scene.show();
    }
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
      scene.set('');
      showError(error);
    }
    text = file;
    fill(p, data);
    dialog.scrollTop = 0;
    onOpen();
  }

  function clear() {
    token++;
    id = null;
    text = '';
    if (scene) scene.set('');
    if (downloadUrl) URL.revokeObjectURL(downloadUrl);
    downloadUrl = '';
  }

  // What a close leaves to do. The dialog's `close` event comes a frame late, seconds on a slow machine, and Forward may be
  // there first: a close of the page's own does this at once, the event is for the browser's (Esc).
  function closed() {
    // Open again: the new detail owns the state. No `id`: this close was handled already.
    if (dialog.open || id === null) return;
    clear();
    document.title = title;
    if (scene?.shown) onStage.rest(); // gives the large preview back
    if (history.state?.detail && location.hash) history.back(); // the entry the open pushed: Back and close are the same step
    else setHash('');
    onClose();
    const back = opener && opener.isConnected ? opener : null;
    opener = null;
    if (back) back.focus({ preventScroll: true });
  }
  function close() {
    if (!dialog.open) return;
    dialog.close();
    closed();
  }
  dialog.addEventListener('close', closed);
  $('#pr-close').addEventListener('click', close);

  return {
    get id() { return id; },
    open,
    close,
    /** The page is left: closed without a step in the history or a title, which are the next page's already. */
    leave() {
      opener = null;
      if (id === null) return;
      clear();
      dialog.close();
    },
    /** `on`: another keyboard to preview on, { layout, text }. */
    setLayout(on, madeOn) {
      if (!scene) return;
      scene.useBoard(on);
      if (text && scene.shown) play(text, madeOn);
    },
  };
}
