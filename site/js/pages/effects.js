// Effects: the basics as one big list by what they do in a look, and a list with all the others (gen/effects.json). The
// picked one plays on the board with the picked colours, speed and its own settings (effects/dials.js). A base plays alone;
// every other effect lies over a still base, as in the app. With Painted keys the visitor colours the keys by hand. Every
// change is a new look.

import { loadEffects } from '../data.js';
import { createDials } from '../effects/dials.js';
import { createListbox } from '../listbox.js';

const $ = (s) => document.querySelector(s);
const PAINT_START = { KeyW: 0, KeyA: 0, KeyS: 0, KeyD: 0, Escape: 1, ArrowUp: 2, ArrowDown: 2, ArrowLeft: 2, ArrowRight: 2 };
const BASE_LIGHT = 0.24; // brightness of the still base under an effect: the effect stands out
// `speed`: the effect has one. Names and roles are in the template.
const BASICS = {
  static: { text: 'One colour on every key, or a still blend from the first colour to the last.' },
  breathing: { text: 'All keys swell and fade, one breath per colour.', speed: 1 },
  wave: { text: 'Your colours roll across the board as one looping blend.', speed: 0.8 },
  spectrum: { text: 'All keys change colour together, through your colours in order.', speed: 1 },
  ripple: { text: 'Rings spread from each key you press, through your colours in order.', speed: 1.4 },
  fade: { text: 'Keys you press light up, stay lit while you hold them and fade when you let go.', speed: 0.8 },
  paint: { text: 'Pick a colour, then click or type the keys you want in it.' },
};
const ROLES = {
  base: 'A base lights the whole keyboard on its own.',
  animated: 'It moves over a base, here a still one.',
  reactive: 'Reactive effects lie over a base, here a still one.',
  painted: 'Painted keys lie over a base, here a still one.',
};
const LISTED = [['base', 'Base: lights the whole keyboard'], ['animated', 'Animated: moves over a base'], ['reactive', 'Reactive: answers your typing']];
const SETS = [
  ['#2fe6ff', '#2f6bff', '#a04dff'],
  ['#ffd23f', '#ff7a1f', '#ff2f5e'],
  ['#e8ff5a', '#1fe08a', '#0aa3c2'],
  ['#ffffff', '#ff8fc7', '#ff2f8e'],
];
const OWN = 'own'; // the set of a listed effect's own colours
const blend = (colors) => `linear-gradient(90deg, ${colors.join(', ')})`;

export async function effects({ stage }) {
  const form = $('#effects-form');
  const text = $('#effects-text');
  const speed = $('#effects-speed');
  const words = [...form.querySelectorAll('input[name="effect"]')];
  const sets = [...form.querySelectorAll('input[name="set"]')];
  const own = sets.find((s) => s.value === OWN);
  const all = Object.fromEntries(words.map((w) => [w.value, { ...BASICS[w.value], name: w.nextElementSibling.textContent, role: w.parentElement.dataset.role, type: w.value }]));
  const painted = new Map(Object.entries(PAINT_START).map(([key, i]) => [key, SETS[1][i]]));
  // read from the form: it may have been used while the engine was on its way
  let effect = words.find((w) => w.checked).value;
  let set = sets.find((s) => s.checked).value;
  let lastSet = set; // of the four: what a basic goes back to
  let tuned = null; // the effect whose settings the panel holds
  const dials = createDials({ tune: $('#effects .tune'), onChange: () => apply() });

  const colours = () => (set === OWN ? all[effect].spec.colors : SETS[set]);
  const layersOf = () => {
    const { role, type, spec, speed: rate = spec?.speed } = all[effect];
    const settings = dials.changed;
    const top = type === 'paint' ? { type, keys: Object.fromEntries(painted) } : { ...(spec ?? { type }), colors: colours(), ...(rate ? { speed: rate * (Number(speed.value) / 100) } : {}), ...(settings ? { settings } : {}) };
    return [{ name: effect, effect: top }, ...(role === 'base' ? [] : [{ name: 'Base', effect: { type: 'static', colors: [colours().at(-1)] }, brightness: BASE_LIGHT }])];
  };

  const brushes = document.querySelectorAll('#effects-brush input');
  const brush = () => colours()[[...brushes].findIndex((b) => b.checked)] ?? colours()[0];
  const [stageNow, more] = await Promise.all([stage, loadEffects().catch((e) => {
    console.warn(e); // the basics need none of it
    return { effects: [], basics: {} };
  })]);
  const scene = stageNow.scene({
    slot: $('.effects__stage'), ghost: true, types: true,
    view: (narrow) => ({ yaw: 0, pitch: narrow ? 58 : 50, fov: 24, fit: 0.96, maxH: 0.96, anchor: [0, 0] }),
    onKey: (id, down) => {
      if (effect !== 'paint') return false;
      if (down) {
        if (painted.get(id) === brush()) painted.delete(id);
        else painted.set(id, brush());
        apply();
      }
      return true;
    },
  });
  const apply = () => {
    const layers = layersOf();
    // a file with settings is of schema 5 at least; the engine here is of the same build and reads them all
    scene.set(JSON.stringify({ schema: layers[0].effect.settings ? 5 : 4, kind: 'profile', name: effect, brightness: 1, layers }));
  };

  function show() {
    const e = all[effect];
    const timed = !!(e.speed ?? e.spec?.speed);
    text.textContent = `${e.text} ${ROLES[e.role]}`;
    form.dataset.effect = effect;
    speed.disabled = !timed;
    $('#effects-speed-row').hidden = !timed;
    $('#effects-brush').hidden = effect !== 'paint';
    own.hidden = !e.spec;
    if (e.spec) own.style.setProperty('--c', blend(e.spec.colors));
    for (const s of sets) s.checked = s.value === set;
    brushes.forEach((b, i) => b.style.setProperty('--c', colours()[i]));
    if (tuned !== effect) {
      tuned = effect;
      dials.use(e.name, e.dials);
    }
    apply();
  }

  let list = null;
  for (const w of words) all[w.value].dials = more.basics[w.value] ?? [];
  const listed = more.effects;
  if (listed.length) {
    for (const e of listed) all[e.id] = { name: e.name, text: e.text, role: e.role, spec: e.effect, dials: e.settings };
    list = createListbox({
      root: $('#effects-more'),
      label: `${listed.length} more`,
      placeholder: 'Choose an effect',
      groups: LISTED.map(([role, title]) => ({ key: role, title, items: listed.filter((e) => e.role === role).map((e) => ({ id: e.id, label: e.name })) })),
      value: '',
      onChange: (id) => {
        effect = id;
        for (const w of words) w.checked = false;
        set = OWN; // an effect comes in the colours it was made with
        show();
      },
    });
    $('#effects-more').hidden = false;
  }

  form.addEventListener('submit', (e) => e.preventDefault());
  form.addEventListener('change', (e) => {
    if (e.target.closest('.dials')) return; // a setting: effects/dials.js
    if (e.target.name === 'effect') {
      effect = e.target.value;
      set = lastSet;
      list?.setValue('');
    }
    if (e.target.name === 'set') {
      set = e.target.value;
      if (set !== OWN) lastSet = set;
    }
    show();
  });
  speed.addEventListener('input', apply);
  for (const s of sets) if (s !== own) s.style.setProperty('--c', blend(SETS[s.value]));
  show();
  return { enter: (how) => scene.show(how), prepare: scene.study };
}
