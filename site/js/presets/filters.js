// The filter bar of the presets page: a search, what a preset is made of and the tags. It says which presets match; the page shows them.

const $ = (s) => document.querySelector(s);

const GROUPED = ['animated', 'reactive']; // tags that say what the groups say: no buttons of their own

/** presets: the index entries. onChange(): the visitor changed a filter. */
export function createFilters(presets, onChange) {
  const search = $('#pr-search');
  const clearButton = $('#pr-clear');
  const radios = [...document.querySelectorAll('input[name="made"]')];
  const tags = new Set();

  const buttons = [...new Set(presets.flatMap((p) => p.tags))].filter((t) => !GROUPED.includes(t)).sort().map((tag) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'chip';
    b.textContent = tag;
    b.setAttribute('aria-pressed', 'false');
    b.addEventListener('click', () => {
      if (!tags.delete(tag)) tags.add(tag);
      changed();
    });
    return b;
  });
  $('#tag-filter').replaceChildren(...buttons);

  const made = () => radios.find((r) => r.checked).value;
  const active = () => search.value.trim() !== '' || made() !== 'all' || tags.size > 0;

  function changed() {
    for (const b of buttons) b.setAttribute('aria-pressed', String(tags.has(b.textContent)));
    clearButton.hidden = !active();
    onChange();
  }

  function clear() {
    search.value = '';
    radios[0].checked = true;
    tags.clear();
    changed();
    search.focus();
  }

  search.addEventListener('input', changed);
  for (const r of radios) r.addEventListener('change', changed);
  clearButton.addEventListener('click', clear);
  $('#pr-empty-clear').addEventListener('click', clear);

  return {
    /** The group picked, or 'all'. */
    get made() { return made(); },
    pick(value) {
      const radio = radios.find((r) => r.value === value);
      radio.checked = true;
      radio.focus({ preventScroll: true });
      changed();
    },
    matches(p) {
      if (made() !== 'all' && p.made !== made()) return false;
      for (const t of tags) if (!p.tags.includes(t)) return false;
      const q = search.value.trim().toLowerCase();
      return !q || [p.name, p.author, p.description, ...p.tags, ...p.layers.map((l) => l.effect)].join(' ').toLowerCase().includes(q);
    },
  };
}
