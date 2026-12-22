'use strict';
// What a look is made of: the pile of its layers, the base at the bottom as the ground, what lies on it above.

/** The words and marks of the app for a layer at its place (`crates/gui/src/roles.rs`, `ui/parts/icon.slint`). */
const ROLES = {
  base: ['Base', 'M4.5 12h15a1.5 1.5 0 0 1 1.5 1.5v4a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5v-4A1.5 1.5 0 0 1 4.5 12z'],
  animated: ['Animated', 'M3 9.5c2-3.4 4-3.4 6 0s4 3.4 6 0 4-3.4 6 0M3 16.5c2-3.4 4-3.4 6 0s4 3.4 6 0 4-3.4 6 0'],
  colour: ['Colour', 'M12 3.5c3.4 4 5.8 7 5.8 10.4a5.8 5.8 0 0 1-11.6 0C6.2 10.5 8.6 7.5 12 3.5z'],
  reactive: ['Reactive', 'M8 11.5h8a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2v-4.5a2 2 0 0 1 2-2zM12 3v4.5M4.5 5l2.3 3.5M19.5 5l-2.3 3.5'],
  painted: ['Painted', 'M14.5 4.5l5 5-7 7-5-5 7-7zM7.5 11.5L4 15c-1 1-1 3 0 4s3 1 4 0l3.5-3.5'],
};

/** How a layer meets those below; `blend`, the usual way, is not worth a word. */
const MIXES = {
  cover: ['Cover', 'Hides the layers below, dark keys too'],
  add: ['Add', 'Adds its light to the layers below'],
  brightest: ['Brightest', 'The brighter light wins'],
  tint: ['Tint', 'Colours the layers below, their motion stays'],
  reveal: ['Reveal', 'Shows the layers below only where this one is lit'],
  cut_out: ['Cut out', 'Turns the layers below off where this one is lit'],
  contrast: ['Contrast', 'Stands out against any colour below'],
};

/** The groups of the page: id, name, what such a look does. */
const KINDS = [
  ['base', 'Base only', 'One layer lights the whole keyboard.'],
  ['animated', 'Base + animated', 'Something moves over the base by itself.'],
  ['reactive', 'Base + reactive', 'The layer on top answers when you type. Click the keys to try it.'],
  ['both', 'Base + both', 'Something moves over the base, and typing adds to it.'],
  ['painted', 'Base + painted', 'Some keys have a colour of their own, the base lights the rest.'],
];

function kindOf(preset) {
  const has = (role) => preset.layers.some((l) => l.role === role);
  const moves = has('animated') || has('colour');
  if (has('reactive')) return moves ? 'both' : 'reactive';
  if (moves) return 'animated';
  return has('painted') ? 'painted' : 'base';
}

/** The pointer rests this long on a layer before it shows alone, so crossing a card changes nothing. */
const REST_MS = 120;

/** The colours of a layer as the board shows them. */
const shades = (layer) => layer.colors.map((hex) => {
  const part = (i) => lit(parseInt(hex.slice(1 + 2 * i, 3 + 2 * i), 16) * layer.brightness, CAP[i]);
  return `rgb(${part(0)} ${part(1)} ${part(2)})`;
});

function mark(role) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', ROLES[role][1]);
  svg.append(path);
  return svg;
}

/** The layers of a preset, the top one first. One shows alone while pointed at, or until the next click once clicked. */
function layerList(preset, player) {
  const single = preset.layers.length === 1;
  const list = el('ol', { className: 'layers' });
  list.setAttribute('aria-label', `Layers of ${preset.name}, the top one first`);
  let held = null;
  let timer = 0;

  function show(i) {
    clearTimeout(timer);
    player.show(i);
    list.classList.toggle('alone', i !== null);
    rows.forEach((row, n) => {
      row.classList.toggle('shown', n === i);
      row.setAttribute('aria-pressed', String(n === held));
    });
  }

  const rows = preset.layers.map((layer, i) => {
    const mix = MIXES[layer.mix];
    const ground = layer.role === 'base';
    const row = el(single ? 'div' : 'button', { className: ground ? 'layer ground' : 'layer' },
      mark(layer.role),
      el('strong', { textContent: ROLES[layer.role][0] }),
      el('span', { className: 'what', textContent: layer.label + (mix ? `, ${mix[0].toLowerCase()}` : '') }));
    const colors = shades(layer);
    if (ground) {
      const floor = el('span', { className: 'floor' });
      floor.style.background = `linear-gradient(90deg, ${[...colors, colors.at(-1)].slice(0, Math.max(2, colors.length)).join(', ')})`;
      row.append(floor);
    } else {
      row.append(el('span', { className: 'dots' }, ...colors.map((color) => {
        const dot = el('i');
        dot.style.background = color;
        return dot;
      })));
    }
    if (mix) row.title = mix[1];
    if (single) return row;
    row.type = 'button';
    row.setAttribute('aria-pressed', 'false');
    row.onclick = () => {
      held = held === i ? null : i;
      show(held);
    };
    const rest = (to) => (event) => {
      if (event.pointerType !== 'mouse') return;
      clearTimeout(timer);
      timer = setTimeout(() => show(to()), REST_MS);
    };
    row.onpointerenter = rest(() => i);
    row.onpointerleave = rest(() => held);
    return row;
  });
  list.append(...rows.map((row) => el('li', {}, row)));
  return list;
}
