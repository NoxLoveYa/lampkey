// A custom listbox for a short list of grouped choices ("Preview on"): a button that opens a list (CSS: controls.css).
// ARIA: button[aria-haspopup=listbox][aria-expanded] + [role=listbox] > [role=group] > [role=option].
// Keys: Up/Down, Home/End, PageUp/PageDown, type-ahead, Enter/Space choose, Esc closes and returns to the button, Tab leaves.
// Outside click closes. On a phone the popover is a bottom sheet (CSS).

let uid = 0;

/**
 * @param {{ root: HTMLElement, label: string, groups: { key: string, title: string, items: { id: string, label: string }[] }[], value: string, placeholder?: string, onChange: (id: string) => void }} o
 * `placeholder` is the text of the button while no item is chosen (`value` '').
 * `root` is an empty element; the button and the popover are made inside it. Returns { setValue, value, button, open, close }.
 */
export function createListbox({ root, label, groups, value, placeholder = '', onChange }) {
  const n = ++uid;
  const items = groups.flatMap((g) => g.items);
  const labelOf = (id) => items.find((i) => i.id === id)?.label ?? placeholder;
  root.classList.add('lb');

  const lab = document.createElement('span');
  lab.className = 'lb__label';
  lab.id = `lb${n}-label`;
  lab.textContent = label;

  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'lb__btn cap cap--small';
  button.id = `lb${n}-btn`;
  button.setAttribute('aria-haspopup', 'listbox');
  button.setAttribute('aria-expanded', 'false');
  button.setAttribute('aria-labelledby', `${lab.id} lb${n}-value`);
  button.innerHTML = `<span class="lb__value" id="lb${n}-value"></span><svg class="lb__chev" viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6.2 8 10l4-3.8" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
  const valueEl = button.firstElementChild;

  const pop = document.createElement('div');
  pop.className = 'lb__pop';
  pop.hidden = true;
  const list = document.createElement('div');
  list.className = 'lb__list';
  list.setAttribute('role', 'listbox');
  list.setAttribute('aria-labelledby', lab.id);
  list.tabIndex = -1;
  const opts = [];
  groups.forEach((g, gi) => {
    const grp = document.createElement('div');
    grp.className = 'lb__group';
    grp.setAttribute('role', 'group');
    const head = document.createElement('div');
    head.className = 'lb__head';
    head.id = `lb${n}-g${gi}`;
    head.textContent = g.title;
    grp.setAttribute('aria-labelledby', head.id);
    grp.append(head);
    g.items.forEach((it, ii) => {
      const o = document.createElement('div');
      o.className = 'lb__opt';
      o.id = `lb${n}-o${gi}-${ii}`;
      o.setAttribute('role', 'option');
      o.setAttribute('aria-selected', 'false');
      o.dataset.id = it.id;
      o.innerHTML = '<span class="lb__text"></span><svg class="lb__tick" viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 8.4 3 3 6-6.4" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>';
      o.firstElementChild.textContent = it.label;
      o._label = it.label.toLowerCase();
      opts.push(o);
      grp.append(o);
    });
    list.append(grp);
  });
  pop.append(list);
  root.append(lab, button, pop);

  let current = value;
  let active = -1;
  let typed = '';
  let typedAt = 0;
  const searching = () => typed !== '' && performance.now() - typedAt < 700; // Space extends the word while one is being typed

  function paint() {
    valueEl.textContent = labelOf(current);
    button.dataset.value = current;
    for (const o of opts) o.setAttribute('aria-selected', String(o.dataset.id === current));
  }

  function activate(i, scroll = true) {
    active = Math.max(0, Math.min(opts.length - 1, i));
    opts.forEach((o, k) => o.classList.toggle('is-active', k === active));
    list.setAttribute('aria-activedescendant', opts[active].id);
    if (scroll) opts[active].scrollIntoView({ block: 'nearest' });
  }

  const isOpen = () => !pop.hidden;

  function open() {
    if (isOpen() || !opts.length) return;
    // up when there is more room above the button than below it (a bottom sheet on a phone ignores this)
    const r = button.getBoundingClientRect();
    const below = innerHeight - r.bottom;
    const up = below < 320 && r.top > below;
    root.classList.toggle('lb--up', up);
    root.style.setProperty('--room', `${Math.max(160, (up ? r.top : below) - 44)}px`); // the list ends on the screen
    pop.hidden = false;
    button.setAttribute('aria-expanded', 'true');
    activate(Math.max(0, opts.findIndex((o) => o.dataset.id === current)));
    list.focus({ preventScroll: true });
    document.addEventListener('pointerdown', outside, true);
  }

  function close(refocus = true) {
    if (!isOpen()) return;
    pop.hidden = true;
    button.setAttribute('aria-expanded', 'false');
    list.removeAttribute('aria-activedescendant');
    document.removeEventListener('pointerdown', outside, true);
    if (refocus) button.focus();
  }

  function outside(e) {
    if (!root.contains(e.target)) close(false);
  }

  function choose(i) {
    const id = opts[i].dataset.id;
    close();
    if (id === current) return;
    current = id;
    paint();
    onChange(id);
  }

  button.addEventListener('click', () => (isOpen() ? close() : open()));
  button.addEventListener('keydown', (e) => {
    if (['ArrowDown', 'ArrowUp'].includes(e.key)) {
      e.preventDefault();
      open();
    }
  });
  list.addEventListener('keydown', (e) => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[e.key];
    if (step) {
      e.preventDefault();
      activate(active + step);
    } else if (e.key === 'Home') {
      e.preventDefault();
      activate(0);
    } else if (e.key === 'End') {
      e.preventDefault();
      activate(opts.length - 1);
    } else if (e.key === 'Enter' || (e.key === ' ' && !searching())) {
      e.preventDefault();
      choose(active);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation(); // the dialog around it must not close too
      close();
    } else if (e.key === 'Tab') {
      close(false);
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (e.key === ' ') e.preventDefault(); // a space in a word being typed: no scroll
      const t = performance.now();
      typed = t - typedAt > 700 ? e.key.toLowerCase() : typed + e.key.toLowerCase();
      typedAt = t;
      // a repeated single letter walks through the matches; a longer word narrows to its first
      const from = typed.length === 1 ? active + 1 : active;
      const order = [...opts.keys()].map((k) => (k + from) % opts.length);
      const hit = order.find((k) => opts[k]._label.startsWith(typed));
      if (hit !== undefined) activate(hit);
    }
  });
  list.addEventListener('click', (e) => {
    const o = e.target.closest('.lb__opt');
    if (o) choose(opts.indexOf(o));
  });
  list.addEventListener('pointermove', (e) => {
    const o = e.target.closest('.lb__opt');
    if (o && opts.indexOf(o) !== active) activate(opts.indexOf(o), false);
  });
  list.addEventListener('focusout', (e) => {
    if (isOpen() && !root.contains(e.relatedTarget)) close(false);
  });

  paint();
  return {
    button,
    get value() { return current; },
    setValue(id) { current = id; paint(); },
    open,
    close,
  };
}
