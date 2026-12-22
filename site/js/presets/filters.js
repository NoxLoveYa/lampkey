// The filter bar of the presets page: a search, the kind and the tags. It says which presets match; the page shows them.

const $ = (s) => document.querySelector(s);

/** presets: the index entries. onChange(): the visitor changed a filter. */
export function createFilters(presets, onChange) {
  const search = $('#pr-search');
  const clearButton = $('#pr-clear');
  const kinds = [...document.querySelectorAll('input[name="kind"]')];
  const tags = new Set();

  const buttons = [...new Set(presets.flatMap((p) => p.tags))].sort().map((tag) => {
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

  const kind = () => kinds.find((r) => r.checked).value;
  const active = () => search.value.trim() !== '' || kind() !== 'all' || tags.size > 0;

  function changed() {
    for (const b of buttons) b.setAttribute('aria-pressed', String(tags.has(b.textContent)));
    clearButton.hidden = !active();
    onChange();
  }

  function clear() {
    search.value = '';
    kinds[0].checked = true;
    tags.clear();
    changed();
    search.focus();
  }

  search.addEventListener('input', changed);
  for (const r of kinds) r.addEventListener('change', changed);
  clearButton.addEventListener('click', clear);
  $('#pr-empty-clear').addEventListener('click', clear);

  return {
    matches(p) {
      if (kind() !== 'all' && p.kind !== kind()) return false;
      for (const t of tags) if (!p.tags.includes(t)) return false;
      const q = search.value.trim().toLowerCase();
      return !q || [p.name, p.author, p.description, ...p.tags].join(' ').toLowerCase().includes(q);
    },
  };
}
