// The install section: the consent switch of step two is the point of it. Until it is on, the keyboard of step three has no
// light; then it plays. The board is the flat one, so this section holds no WebGL context.

import { loadLayout } from '../data.js';
import { motion } from '../motion.js';
import { createPlayer } from '../player.js';
import { STILL_AT } from '../scene/stage.js';

const $ = (s) => document.querySelector(s);
const PLAYS = JSON.stringify({
  schema: 2, kind: 'profile', name: 'Installed', brightness: 1,
  layers: [
    { name: 'Your keys', effect: { type: 'ripple', speed: 1.4, colors: ['#ffffff', '#ffe08a', '#ff5c4d'] } },
    { name: 'Wave', effect: { type: 'wave', speed: 0.6, direction: 'right', colors: ['#ffd23f', '#ff8a5c', '#ff6fb5', '#c58cff'] } },
  ],
});

export async function install(engine) {
  const agree = $('#install-agree');
  const status = $('#install-status');
  const { layout, text } = await loadLayout('generic/ansi-60');
  const player = createPlayer({ engine, canvas: $('#install-board'), layout, layoutText: text, gl: false, legends: false, margin: 10 });
  const show = () => {
    status.textContent = agree.checked ? 'Fetched once, hash checked.' : 'Nothing downloaded.';
    player.setPreset(agree.checked ? PLAYS : '');
    if (motion.paused) {
      player.pause();
      player.showAt(STILL_AT);
    } else {
      player.play();
    }
  };
  agree.addEventListener('change', show);
  motion.subscribe(show);
  show();
}
