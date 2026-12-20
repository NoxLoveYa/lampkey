// Writes site/layouts/generic/<board>.json: vendor-neutral ANSI boards in the format of
// crates/provider-wooting/layouts/*.json. Run: node scripts/generate-generic-layouts.mjs (from any folder).
// Key ids are KeyboardEvent.code names, the same ones the Wooting files use, so presets match by name.
// The matrix cell is (row, position in the row): these boards drive no hardware.

import fs from 'node:fs';
import path from 'node:path';

const out = path.join(import.meta.dirname, '..', 'site', 'layouts', 'generic');
const k = (id, label, x, y, w = 1, h = 1) => ({ id, label, x, y, w, h });

const letters = (ids, x0, y) => [...ids].map((c, i) => k(`Key${c}`, c, x0 + i, y));
const digits = (y) => ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'].map((d, i) => k(`Digit${d}`, d, 1 + i, y));

/** The 61-key alpha block. `esc` puts Escape where the backquote sits, as 60% boards do. */
function main(y0, esc) {
  return [
    esc ? k('Escape', 'Esc', 0, y0) : k('Backquote', '`', 0, y0),
    ...digits(y0),
    k('Minus', '-', 11, y0), k('Equal', '=', 12, y0), k('Backspace', 'Bksp', 13, y0, 2),
    k('Tab', 'Tab', 0, y0 + 1, 1.5), ...letters('QWERTYUIOP', 1.5, y0 + 1),
    k('BracketLeft', '[', 11.5, y0 + 1), k('BracketRight', ']', 12.5, y0 + 1), k('Backslash', '\\', 13.5, y0 + 1, 1.5),
    k('CapsLock', 'Caps', 0, y0 + 2, 1.75), ...letters('ASDFGHJKL', 1.75, y0 + 2),
    k('Semicolon', ';', 10.75, y0 + 2), k('Quote', "'", 11.75, y0 + 2), k('Enter', 'Enter', 12.75, y0 + 2, 2.25),
    k('ShiftLeft', 'Shift', 0, y0 + 3, 2.25), ...letters('ZXCVBNM', 2.25, y0 + 3),
    k('Comma', ',', 9.25, y0 + 3), k('Period', '.', 10.25, y0 + 3), k('Slash', '/', 11.25, y0 + 3), k('ShiftRight', 'Shift', 12.25, y0 + 3, 2.75),
    k('ControlLeft', 'Ctrl', 0, y0 + 4, 1.25), k('MetaLeft', 'Win', 1.25, y0 + 4, 1.25), k('AltLeft', 'Alt', 2.5, y0 + 4, 1.25),
    k('Space', 'Space', 3.75, y0 + 4, 6.25),
    k('AltRight', 'Alt', 10, y0 + 4, 1.25), k('MetaRight', 'Win', 11.25, y0 + 4, 1.25), k('ContextMenu', 'Menu', 12.5, y0 + 4, 1.25), k('ControlRight', 'Ctrl', 13.75, y0 + 4, 1.25),
  ];
}

const fnRow = () => [
  k('Escape', 'Esc', 0, 0),
  ...[1, 2, 3, 4].map((n, i) => k(`F${n}`, `F${n}`, 2 + i, 0)),
  ...[5, 6, 7, 8].map((n, i) => k(`F${n}`, `F${n}`, 6.5 + i, 0)),
  ...[9, 10, 11, 12].map((n, i) => k(`F${n}`, `F${n}`, 11 + i, 0)),
];

const navCluster = (x) => [
  k('PrintScreen', 'Prt', x, 0), k('ScrollLock', 'Scr', x + 1, 0), k('Pause', 'Pau', x + 2, 0),
  k('Insert', 'Ins', x, 1.5), k('Home', 'Home', x + 1, 1.5), k('PageUp', 'PgUp', x + 2, 1.5),
  k('Delete', 'Del', x, 2.5), k('End', 'End', x + 1, 2.5), k('PageDown', 'PgDn', x + 2, 2.5),
  k('ArrowUp', '↑', x + 1, 4.5), k('ArrowLeft', '←', x, 5.5), k('ArrowDown', '↓', x + 1, 5.5), k('ArrowRight', '→', x + 2, 5.5),
];

const numpad = (x) => [
  k('NumLock', 'Num', x, 1.5), k('NumpadDivide', '/', x + 1, 1.5), k('NumpadMultiply', '*', x + 2, 1.5), k('NumpadSubtract', '-', x + 3, 1.5),
  k('Numpad7', '7', x, 2.5), k('Numpad8', '8', x + 1, 2.5), k('Numpad9', '9', x + 2, 2.5), k('NumpadAdd', '+', x + 3, 2.5, 1, 2),
  k('Numpad4', '4', x, 3.5), k('Numpad5', '5', x + 1, 3.5), k('Numpad6', '6', x + 2, 3.5),
  k('Numpad1', '1', x, 4.5), k('Numpad2', '2', x + 1, 4.5), k('Numpad3', '3', x + 2, 4.5), k('NumpadEnter', 'Ent', x + 3, 4.5, 1, 2),
  k('Numpad0', '0', x, 5.5, 2), k('NumpadDecimal', '.', x + 2, 5.5),
];

// The 75% board drops the F-row gap, the Insert and the numpad; Delete, Home, PgUp, PgDn and End run down its right side.
function board75() {
  const keys = main(1.5, false).filter((c) => !['ShiftRight', 'AltRight', 'MetaRight', 'ContextMenu', 'ControlRight'].includes(c.id));
  keys.push(k('ShiftRight', 'Shift', 12.25, 4.5, 1.75), k('AltRight', 'Alt', 10, 5.5), k('ControlRight', 'Ctrl', 11, 5.5));
  keys.push(k('ArrowUp', '↑', 14.25, 4.5), k('ArrowLeft', '←', 13.25, 5.5), k('ArrowDown', '↓', 14.25, 5.5), k('ArrowRight', '→', 15.25, 5.5));
  keys.push(k('Delete', 'Del', 15.25, 0), k('Home', 'Home', 15.25, 1.5), k('PageUp', 'PgUp', 15.25, 2.5), k('PageDown', 'PgDn', 15.25, 3.5), k('End', 'End', 15.25, 4.5));
  return [...fnRow(), ...keys];
}

// 104 keys. The nav block sits 0.25u right of the alpha block, the numpad 0.25u right of the nav block.
const full = () => [...fnRow(), ...main(1.5, false), ...navCluster(15.25), ...numpad(18.5)];
const tkl = () => [...fnRow(), ...main(1.5, false), ...navCluster(15.25)];
const sixty = () => main(0, true);

const BOARDS = [
  ['ansi-full', 'Generic full-size (ANSI)', full, [22.5, 6.5]],
  ['ansi-tkl', 'Generic TKL (ANSI)', tkl, [18.25, 6.5]],
  ['ansi-75', 'Generic 75% (ANSI)', board75, [16.25, 6.5]],
  ['ansi-60', 'Generic 60% (ANSI)', sixty, [15, 5]],
];

fs.mkdirSync(out, { recursive: true });
for (const [slug, name, build, size] of BOARDS) {
  const rowOf = (c) => Math.round(c.y * 2) / 2;
  const rows = new Map();
  const keys = build();
  for (const c of keys) {
    const r = rowOf(c);
    if (!rows.has(r)) rows.set(r, []);
    rows.get(r).push(c);
  }
  const order = [...rows.keys()].sort((a, b) => a - b);
  const cell = new Map();
  order.forEach((r, ri) => rows.get(r).sort((a, b) => a.x - b.x).forEach((c, ci) => cell.set(c.id, [ri, ci])));
  const ids = new Set(keys.map((c) => c.id));
  if (ids.size !== keys.length) throw new Error(`${slug}: a key id appears twice`);
  const lines = keys.map((c) => `    ${JSON.stringify({ id: c.id, label: c.label, rect: [c.x, c.y, c.w, c.h], matrix: cell.get(c.id) })}`);
  const text = `{\n  "id": "generic/${slug}",\n  "name": ${JSON.stringify(name)},\n  "model": "Generic",\n  "variant": "ANSI",\n  "verified": false,\n  "size": ${JSON.stringify(size)},\n  "keys": [\n${lines.join(',\n')}\n  ]\n}\n`;
  fs.writeFileSync(path.join(out, `${slug}.json`), text);
  console.log(`${slug}: ${keys.length} keys`);
}
