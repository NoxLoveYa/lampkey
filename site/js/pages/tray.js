// Tray: open and close the app's window from the taskbar. The window goes, the keyboard keeps playing, and the big figure
// says which memory target counts now.

const $ = (s) => document.querySelector(s);
// written here: a merge into the preset library cannot break the page
const PLAYS = JSON.stringify({
  schema: 2, kind: 'profile', name: 'Sunset', brightness: 1,
  layers: [{ effect: { type: 'wave', speed: 0.6, direction: 'right', colors: ['#c2185b', '#ff7043', '#ffca28'] } }],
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
  // the keyboard of the window: five rows of fifteen, `--x` picks the colour of the column (pages.css)
  $('#window-keys').replaceChildren(...Array.from({ length: 75 }, (_, i) => {
    const key = document.createElement('i');
    key.style.setProperty('--x', String(i % 15));
    return key;
  }));
}

export async function tray({ stage }) {
  const scene = (await stage).scene({
    slot: $('.tray__stage'), sway: 4,
    view: (narrow) => (narrow
      ? { yaw: 24, pitch: 34, fov: 32, fit: 1.0, anchor: [0, 0] }
      : { yaw: 24, pitch: 30, fov: 32, fit: 0.92, anchor: [-0.06, 0.02] }),
  });
  scene.set(PLAYS);
  return { enter: (how) => scene.show(how) };
}
