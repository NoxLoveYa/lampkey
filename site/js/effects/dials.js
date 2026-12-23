// The settings of the picked effect, as the app's "More settings": they open in place of the words, the colours and the
// speed. What there is to set comes from gen/effects.json alone. Only what differs from its default is kept and sent.

const rounded = (v) => Math.round(v * 1000) / 1000;
const several = (v, word) => `${v} ${word}${v === 1 ? '' : 's'}`;
/** One decimal, or as many as a finer step has. */
const exact = (v, dial) => v.toFixed(Math.max(1, String(dial.step).split('.')[1]?.length ?? 0));
/** The value on screen and as a screen reader says it, by unit. */
const WRITTEN = { percent: (v) => `${v}%`, seconds: (v, dial) => (v === 0 ? '0 s' : `${exact(v, dial)} s`), keys: (v, dial) => `${exact(v, dial)} keys`, count: (v) => `${v}` };
const SAID = { percent: (v) => `${v} percent`, seconds: (v) => several(v, 'second'), keys: (v) => several(v, 'key'), count: (v) => `${v}` };

const make = (tag, props) => Object.assign(document.createElement(tag), props);

/** As the app does it (crates/core/src/dial.rs): sets one value, pushes the other of a pair along and drops a default. */
function setDial(dials, values, dial, value) {
  const get = (d) => values[d.id] ?? d.default;
  const put = (d, v) => {
    if (v === d.default) delete values[d.id];
    else values[d.id] = v;
  };
  if (dial.above) {
    const low = dials.find((d) => d.id === dial.above.id);
    if (low && get(low) > value - dial.above.gap) put(low, rounded(value - dial.above.gap));
  }
  for (const high of dials) {
    if (high.above?.id === dial.id && get(high) < value + high.above.gap) put(high, rounded(value + high.above.gap));
  }
  put(dial, value);
}

/** `tune`: the sheet of the controls (template.html); `onChange`: a value changed. */
export function createDials({ tune, onChange }) {
  const more = tune.querySelector('.tune__more');
  const panel = tune.querySelector('.dials');
  const title = panel.querySelector('.dials__title');
  const rows = panel.querySelector('.dials__rows');
  const [resetAll, close] = panel.querySelectorAll('.dials__head button');
  let dials = [];
  let values = {};
  let paints = [];

  const paint = () => {
    for (const p of paints) p();
    resetAll.disabled = !Object.keys(values).length;
  };
  const change = (dial, value) => {
    setDial(dials, values, dial, value);
    paint();
    onChange();
  };
  const first = () => rows.querySelector('input:not([type="radio"]), input:checked');
  const toggle = (open) => {
    tune.toggleAttribute('data-settings', open);
    more.setAttribute('aria-expanded', String(open));
  };
  const shut = () => {
    toggle(false);
    more.focus();
  };

  function row(dial) {
    const el = make('div', { className: 'dial' });
    el.dataset.dial = dial.id;
    const id = `dial-${dial.id}`;
    const reset = make('button', { type: 'button', className: 'chip chip--icon dial__reset', innerHTML: '<svg aria-hidden="true"><use href="#undo"/></svg>' });
    reset.setAttribute('aria-label', `Reset ${dial.label}`);
    let show;
    let control;
    if (dial.unit === 'choice') {
      const name = make('span', { id, className: 'dial__name', textContent: dial.label });
      const seg = make('div', { className: 'seg' });
      seg.setAttribute('role', 'radiogroup');
      seg.setAttribute('aria-labelledby', id);
      const radios = dial.choices.map((choice, i) => {
        const input = make('input', { type: 'radio', name: id, value: i });
        const label = make('label', {});
        label.append(input, make('span', { textContent: choice }));
        seg.append(label);
        input.addEventListener('change', () => change(dial, i));
        return input;
      });
      el.append(name, seg);
      el.classList.toggle('dial--wide', dial.choices.length > 2); // more than two names take a line of their own
      control = () => radios.find((r) => r.checked);
      show = (v) => { radios[v].checked = true; };
      reset.title = `Back to ${dial.choices[dial.default]}`;
    } else {
      const name = make('label', { htmlFor: id, className: 'dial__name', textContent: dial.label });
      const input = make('input', { type: 'range', id, className: 'slider', min: dial.min, max: dial.max, step: dial.step, value: dial.default });
      const out = make('output', {});
      out.htmlFor.add(id);
      // room for its longest value, so that nothing moves while dragging
      out.style.minWidth = `${Math.max(WRITTEN[dial.unit](dial.min, dial).length, WRITTEN[dial.unit](dial.max, dial).length)}ch`;
      input.addEventListener('input', () => change(dial, rounded(Number(input.value))));
      el.append(name, input, out);
      control = () => input;
      show = (v) => {
        input.value = v; // a pushed value may lie between two steps: the thumb takes the nearest, the number says it
        input.style.setProperty('--v', `${((v - dial.min) / (dial.max - dial.min)) * 100}%`);
        input.setAttribute('aria-valuetext', SAID[dial.unit](v));
        out.textContent = WRITTEN[dial.unit](v, dial);
      };
      reset.title = `Back to ${WRITTEN[dial.unit](dial.default, dial)}`;
    }
    reset.addEventListener('click', () => {
      change(dial, dial.default);
      control().focus(); // the button is gone with the change
    });
    el.append(reset);
    paints.push(() => {
      const v = values[dial.id] ?? dial.default;
      show(v);
      reset.toggleAttribute('data-idle', v === dial.default);
    });
    return el;
  }

  more.addEventListener('click', () => {
    toggle(true);
    first().focus();
  });
  close.addEventListener('click', shut);
  resetAll.addEventListener('click', () => {
    values = {};
    paint();
    onChange();
    first().focus(); // the button is disabled with the change
  });
  panel.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    shut();
  });

  return {
    /** The settings of the effect now picked, `list` as gen/effects.json gives them: all at their defaults, closed. */
    use(name, list) {
      dials = list;
      values = {};
      paints = [];
      toggle(false);
      more.hidden = !list.length;
      title.textContent = `Settings of ${name}`;
      rows.replaceChildren(...list.map(row));
      paint();
    },
    /** What differs from the default, or null. */
    get changed() { return Object.keys(values).length ? { ...values } : null; },
  };
}
