// Install: the consent switch of step two is the point of it. Until it is on, the keyboard under the steps has no light;
// then it plays.

const $ = (s) => document.querySelector(s);
const PLAYS = JSON.stringify({
  schema: 2, kind: 'profile', name: 'Installed', brightness: 1,
  layers: [
    { name: 'Your keys', effect: { type: 'ripple', speed: 1.4, colors: ['#ffffff', '#ffe08a', '#ff5c4d'] } },
    { name: 'Wave', effect: { type: 'wave', speed: 0.6, direction: 'right', colors: ['#ffd23f', '#ff8a5c', '#ff6fb5', '#c58cff'] } },
  ],
});
const DARK = JSON.stringify({ schema: 2, kind: 'profile', name: 'Dark', brightness: 1, layers: [{ effect: { type: 'static', colors: ['#000000'] } }] });

/** The words of the switch, which need no keyboard; `changed(agreed)` hears of it. */
function consent(changed) {
  const agree = $('#install-agree');
  const show = () => {
    $('#install-status').textContent = agree.checked ? 'Fetched once, hash checked.' : 'Nothing downloaded.';
    $('#install-light').textContent = agree.checked ? 'Lit. Press any key.' : 'Dark until you agree in step 2.';
    changed(agree.checked);
  };
  agree.addEventListener('change', show);
  show();
}

export async function install({ stage }) {
  const scene = (await stage).scene({
    slot: $('.install__stage'), sway: 3,
    view: (narrow) => ({ yaw: narrow ? 14 : 12, pitch: narrow ? 44 : 34, fov: 26, fit: 0.96, maxH: 1, anchor: [0, 0] }),
  });
  consent((agreed) => scene.set(agreed ? PLAYS : DARK));
  return { enter: (how) => scene.show(how) };
}
