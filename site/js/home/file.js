// The file section: a preset as the file it is. Its values are buttons; each press writes the next value into the file and
// the keyboard beside it plays the new text. What the board shows is exactly what the panel says.

import { createStage } from '../scene/stage.js';

const $ = (s) => document.querySelector(s);
const CHOICES = {
  name: ['Ocean wave', 'My wave'],
  speed: [0.8, 1.6, 0.3],
  direction: ['right', 'left', 'up', 'down'],
  color0: ['#0b3d91', '#5b1fd6', '#0f7a4d', '#a3123f'],
  color1: ['#1e88e5', '#ff3d7f', '#27d17c', '#ff7a1f'],
  color2: ['#4dd0e1', '#ffc24d', '#d8ff5a', '#ffe08a'],
};
// what each value button is called to a screen reader, before its value
const FIELDS = { name: 'Name', speed: 'Speed', direction: 'Direction', color0: 'First colour', color1: 'Second colour', color2: 'Third colour' };

export async function file(engine) {
  const panel = $('#file-text');
  const value = Object.fromEntries(Object.entries(CHOICES).map(([k, v]) => [k, v[0]]));
  const stage = await createStage({
    engine, canvas: $('#file-board'), layoutId: 'generic/ansi-75', travel: 10, sway: 4,
    view: (narrow) => ({ yaw: narrow ? 24 : 33, pitch: narrow ? 40 : 38, fov: 32, fit: narrow ? 1.05 : 0.98, maxH: 1.0, anchor: [narrow ? 0 : 0.03, 0] }),
  });
  const text = () => JSON.stringify({
    schema: 2,
    kind: 'effect',
    name: value.name,
    brightness: 1,
    layers: [{ effect: { type: 'wave', speed: value.speed, direction: value.direction, colors: [value.color0, value.color1, value.color2] } }],
  });
  const apply = () => stage.player.setPreset(text(), stage.player.time);
  for (const b of panel.querySelectorAll('button[data-value]')) {
    const key = b.dataset.value;
    const show = () => {
      b.querySelector('span').textContent = typeof value[key] === 'number' ? String(value[key]) : `"${value[key]}"`;
      b.setAttribute('aria-label', `${FIELDS[key]}: ${value[key]}`);
      if (key.startsWith('color')) b.style.setProperty('--c', value[key]);
    };
    b.addEventListener('click', () => {
      const list = CHOICES[key];
      value[key] = list[(list.indexOf(value[key]) + 1) % list.length];
      show();
      apply();
    });
    show();
  }
  apply();
  stage.follow();
}
