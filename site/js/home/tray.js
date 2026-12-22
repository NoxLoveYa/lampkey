// The tray section: open and close the app's window from the taskbar. The window goes, the keyboard keeps playing, and
// the big figure says which memory target counts now. The last section's board, the app's name on the keys, is here too.

import { createStage } from '../scene/stage.js';

const $ = (s) => document.querySelector(s);
// written here as closing() writes its own: a merge into the preset library cannot break the page
const WINDOW_PLAYS = JSON.stringify({
  schema: 2, kind: 'profile', name: 'Aurora', brightness: 1,
  layers: [{ effect: { type: 'wave', speed: 0.6, direction: 'right', colors: ['#1de9b6', '#2f6bff', '#9b5cff'] } }],
});

/** The window and its button: plain page, so they work whatever fails to load. */
export function trayWindow() {
  const scene = $('#tray-scene');
  const button = $('#tray-toggle');
  const figure = $('#tray-figure');
  const note = $('#tray-note');
  const show = (open) => {
    scene.toggleAttribute('data-open', open);
    button.setAttribute('aria-expanded', String(open));
    $('#tray-label').textContent = open ? 'Close the window' : 'Open the window';
    figure.textContent = open ? '50 MB' : '5 MB';
    note.textContent = open ? 'or less: the target for the window while it is open.' : 'or less: the target for the daemon with a static profile.';
  };
  button.addEventListener('click', () => show(!scene.hasAttribute('data-open')));
  show(false);
  // the keyboard of the window: five rows of fifteen, `--x` picks the colour of the column (home.css)
  $('#window-keys').replaceChildren(...Array.from({ length: 75 }, (_, i) => {
    const key = document.createElement('i');
    key.style.setProperty('--x', String(i % 15));
    return key;
  }));
}

export async function tray(engine) {
  const stage = await createStage({
    engine, canvas: $('#tray-board'), layoutId: 'generic/ansi-75', travel: 7, sway: 4,
    view: (narrow) => (narrow
      ? { yaw: 24, pitch: 34, fov: 32, fit: 1.06, anchor: [0, 0] }
      : { yaw: 24, pitch: 30, fov: 32, fit: 0.92, anchor: [-0.06, 0.02] }),
  });
  stage.player.setPreset(WINDOW_PLAYS);
  stage.follow();
}

const WORD = { KeyL: '#8fe4ff', KeyE: '#4aa8ff', KeyD: '#2f6bff', KeyS: '#a04dff', KeyT: '#ff3d7f', KeyR: '#ff7a4d', Enter: '#ffffff' };

export async function closing(engine) {
  const stage = await createStage({
    engine, canvas: $('#close-board'), layoutId: 'generic/ansi-60', travel: 8, sway: 5,
    view: (narrow) => ({ yaw: narrow ? -14 : -12, pitch: 46, fov: 30, fit: narrow ? 1.0 : 0.9, maxH: 1.0, anchor: [0, 0] }),
  });
  stage.player.setPreset(JSON.stringify({
    schema: 2, kind: 'profile', name: 'led-setter', brightness: 1,
    layers: [
      { name: 'Your keys', effect: { type: 'ripple', speed: 1.4, colors: ['#ffffff', '#ff8fc7', '#ff2f5e'] } },
      { name: 'Letters', effect: { type: 'paint', keys: WORD } },
      { name: 'Breath', opacity: 0.5, effect: { type: 'breathing', speed: 0.5, colors: ['#10309c', '#4a1296'] } },
    ],
  }));
  stage.follow();
}
