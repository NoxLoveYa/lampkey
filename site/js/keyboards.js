// The drawings of all keyboard layouts: the page keyboards.html of the site, and the file `cargo xtask layouts` writes, which
// has this script and its data inside (xtask/src/layouts_task/page.rs). So it is a plain script: it imports nothing.
// The address says what is shown: #wooting/80he-iso is one layout, no hash is all of them.

(() => {
  const $ = (s, from = document) => from.querySelector(s);
  const esc = (text) => String(text).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
  const MM = 19.05; // one key unit
  const ISSUES = 'https://github.com/NoxLoveYa/lampkey/issues/new';
  const TICK = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m3 8.6 3.2 3.2L13 4.8" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>';

  const view = $('#kb-view');
  const show = { labels: true, ids: false, cells: false, lights: true };
  let layouts = [];
  let findings = [];
  let picked = null; // the key that stays chosen
  let drawnAt = 0; // the width the view was drawn for

  const keyOf = ([id, label, x, y, w, h, row, col]) => ({ id, label, x, y, w, h, row, col });
  const isLight = (k) => /^Space\.\d$/.test(k.id);
  const round = (v) => String(Math.round(v * 100) / 100);
  const of = (id) => findings.filter((f) => f.layout === id);
  /** `Wooting 80HE, ISO`; a model with one layout goes by its name alone. */
  const variantOf = (l) => (layouts.filter((o) => o.model === l.model).length > 1 ? l.variant : '');
  const nameOf = (l) => [l.model, variantOf(l)].filter(Boolean).join(', ');
  const plural = (n, one) => `${n} ${one}${n === 1 ? '' : 's'}`;
  const oddities = (list) => {
    const errors = list.filter((f) => f.level === 'error').length;
    const rest = list.length - errors;
    return [errors && plural(errors, 'error'), rest && `${rest} ${rest === 1 ? 'oddity' : 'oddities'}`].filter(Boolean).join(', ');
  };

  // ---- the drawing -----------------------------------------------------------------------------------------------------
  const measure = document.createElement('canvas').getContext('2d');
  /** The font size at which `text` fits into `width`, `size` at most. */
  function fit(text, size, width, weight) {
    measure.font = `${weight} ${size}px "Hanken Grotesk", Arial, sans-serif`;
    return Math.min(size, (size * width) / Math.max(measure.measureText(text).width, 1));
  }
  // the arrows as lines: the site's font has two of the four
  const ARROWS = { '←': 180, '↑': -90, '→': 0, '↓': 90 };
  /** An id on one line, or on two where it would get too small: `NumpadMultiply`. */
  const lines = (id, size, width) => (fit(id, size, width, 500) >= size * 0.88 ? [id] : id.replace(/([a-z])([A-Z])/, '$1\n$2').split('\n'));

  /** `unit`: pixels to a key unit. `full`: with rulers, sizes and keys to choose; else the caps alone. `marks`: findings
      by number, to put on their keys. */
  function draw(layout, unit, { full = false, marks = [] } = {}) {
    const [W, H] = layout.size;
    const pad = full ? { l: 34, t: 28, r: 44, b: 44 } : { l: 1, t: 1, r: 1, b: 1 };
    const at = (v) => Math.round(v * unit);
    const wide = unit >= 40; // room for ids and cells
    const tight = unit < 58; // four lines on a key of one unit stand closer
    const out = [];

    if (full) {
      for (let u = 0; u <= W; u++) {
        out.push(`<path class="grid" d="M${at(u) + 0.5} 0V${at(H)}"/><path class="rule" d="M${at(u) + 0.5} -12v6"/>`);
        if (u + 0.4 < W || u === W) out.push(`<text class="num" x="${at(u) + 0.5}" y="-17" text-anchor="middle" font-size="10">${u}</text>`);
      }
      for (let u = 0; u <= H; u++) out.push(`<path class="grid" d="M0 ${at(u) + 0.5}H${at(W)}"/><path class="rule" d="M-12 ${at(u) + 0.5}h6"/><text class="num" x="-17" y="${at(u) + 4}" text-anchor="end" font-size="10">${u}</text>`);
      const [w, h] = [at(W), at(H)];
      // a pad without letters is drawn after its matrix: its units are no millimetres
      const size = (v) => `${round(v)} u${layout.keys.some(([id]) => id === 'KeyQ') ? `, ${Math.round(v * MM)} mm` : ''}`;
      out.push(`<path class="rule" d="M.5 ${h + 8}v18M${w + 0.5} ${h + 8}v18M0 ${h + 20.5}H${w}M${w + 8} .5h18M${w + 8} ${h + 0.5}h18M${w + 20.5} 0V${h}"/>`,
        `<path class="tip" d="M1 ${h + 20.5}l8-3v6zM${w} ${h + 20.5}l-8-3v6zM${w + 20.5} 1l-3 8h6zM${w + 20.5} ${h}l-3-8h6z"/>`,
        `<text class="num" x="${w / 2}" y="${h + 38}" text-anchor="middle" font-size="11">${size(W)}</text>`,
        `<text class="num" transform="translate(${w + 38} ${h / 2}) rotate(-90)" text-anchor="middle" font-size="11">${size(H)}</text>`);
    }

    // The bar over several lights is one cap: its outline first, then the parts on it.
    const bar = layout.keys.map(keyOf).filter(isLight).sort((a, b) => a.x - b.x);
    if (bar.length) {
      const [a, z] = [bar[0], bar.at(-1)];
      out.push(`<rect class="cap-line" x="${at(a.x) + 1.5}" y="${at(a.y) + 1.5}" width="${at(z.x + z.w) - at(a.x) - 3}" height="${at(a.y + a.h) - at(a.y) - 3}" rx="3"/>`);
      if (unit >= 20) for (const k of bar.slice(1)) out.push(`<path class="join" d="M${at(k.x) + 0.5} ${at(k.y) + 5}V${at(k.y + k.h) - 5}"/>`);
    }

    layout.keys.map(keyOf).forEach((k, i) => {
      const [x, y] = [at(k.x), at(k.y)];
      const [w, h] = [at(k.x + k.w) - x, at(k.y + k.h) - y];
      const inner = w - (wide ? 12 : 7);
      const left = x + (wide ? 7 : 4.5);
      const parts = [];
      if (isLight(k)) parts.push(`<rect class="part" x="${x + 2.5}" y="${y + 2.5}" width="${w - 5}" height="${h - 5}" rx="2"/>`);
      else if (k.id === 'Enter' && k.h > 1.5) {
        // the file has the lower part's width; the upper half is a quarter unit wider
        const [n, m] = [at(k.x - 0.25), at(k.y + 1)];
        parts.push(`<path class="cap-line" stroke-linejoin="round" d="M${n + 1.5} ${y + 1.5}H${x + w - 1.5}V${y + h - 1.5}H${x + 1.5}V${m - 1.5}H${n + 1.5}z"/>`);
      } else parts.push(`<rect class="cap-line" x="${x + 1.5}" y="${y + 1.5}" width="${w - 3}" height="${h - 3}" rx="3"/>`);
      if (show.labels && k.label in ARROWS && unit >= 22) {
        const s = wide ? 1 : 0.72;
        parts.push(`<path class="arrow" transform="translate(${left + 6 * s} ${y + (wide ? 13 : 9.5)}) rotate(${ARROWS[k.label]}) scale(${s})" d="M-5.5 0h11M1.5-4l4 4-4 4"/>`);
      } else if (show.labels && k.label && unit >= 22) {
        const size = wide ? (tight ? 13 : 14) : 10.5;
        parts.push(`<text x="${left}" y="${y + (wide ? (tight ? 16 : 18) : 13)}" font-size="${fit(k.label, size, inner, 600).toFixed(1)}">${esc(k.label)}</text>`);
      }
      if (show.ids && wide) {
        const most = tight ? 9.2 : 10.5;
        const two = lines(k.id, most, inner);
        const size = Math.min(...two.map((t) => fit(t, most, inner, 500)));
        two.forEach((t, n) => parts.push(`<text class="id" x="${left}" y="${y + (show.labels ? (tight ? 25 : 30) : 16) + n * (tight ? 8.4 : 10.5)}" font-size="${size.toFixed(1)}">${esc(t)}</text>`));
      }
      if (show.cells && wide) parts.push(`<text class="num" x="${left}" y="${y + h - (tight ? 5 : 7)}" font-size="10">${k.row},${k.col}</text>`);
      if (show.lights) parts.push(`<circle class="lamp" cx="${x + w - (wide ? 9 : unit >= 22 ? 6.5 : 5)}" cy="${y + h - (wide ? (tight ? 8.5 : 10.5) : unit >= 22 ? 6.5 : 5)}" r="${wide ? 3.2 : unit >= 22 ? 2 : 1.4}"/>`);
      const name = `${k.label || k.id}, ${k.id}, row ${k.row}, column ${k.col}`;
      out.push(full
        ? `<g class="kb-key" role="button" aria-pressed="${picked === k.id}" tabindex="${i ? -1 : 0}" data-key="${esc(k.id)}" aria-label="${esc(name)}">${parts.join('')}</g>`
        : parts.join(''));
    });

    // the number of a finding on the corner of each of its keys
    const taken = {};
    marks.forEach((f, n) => {
      for (const id of f.keys) {
        const k = layout.keys.map(keyOf).find((o) => o.id === id);
        if (!k) continue;
        const [x, y] = [at(k.x + k.w) - 5 - 17 * (taken[id] = (taken[id] ?? -1) + 1), at(k.y) + 5];
        out.push(`<circle class="bubble ${f.level}" cx="${x}" cy="${y}" r="8.5"/><text x="${x}" y="${y + 3.7}" text-anchor="middle" font-size="10.5">${n + 1}</text>`);
      }
    });

    const box = [-pad.l, -pad.t, at(W) + pad.l + pad.r, at(H) + pad.t + pad.b];
    const said = full ? `role="group" aria-label="Drawing of the ${esc(nameOf(layout))}. The arrow keys move from key to key."` : 'aria-hidden="true"';
    return `<svg class="kb-draw" ${said} width="${box[2]}" height="${box[3]}" viewBox="${box.join(' ')}">${out.join('')}</svg>`;
  }

  // ---- one keyboard ------------------------------------------------------------------------------------------------------
  function report(layout) {
    const key = picked && layout.keys.map(keyOf).find((k) => k.id === picked);
    const body = [`Layout: ${layout.id}`, `Which key is wrong: ${key ? `${key.id} (row ${key.row}, column ${key.col})` : ''}`, 'What it should be: ', 'How you know (your keyboard, a photo, a link): '].join('\n');
    return `${ISSUES}?${new URLSearchParams({ title: `Keyboard layout: ${layout.id}`, body })}`;
  }

  function read(layout, id) {
    const k = layout.keys.map(keyOf).find((o) => o.id === id);
    $('.kb-read').innerHTML = k
      ? `<b>${esc(k.label || k.id)}</b><span>Key id <i>${esc(k.id)}</i></span><span>Matrix cell <i>${k.row},${k.col}</i></span><span>Stands at <i>${round(k.x)}, ${round(k.y)}</i></span><span>Measures <i>${round(k.w)} by ${round(k.h)} u</i></span>`
      : '<span>Choose a key to read its details.</span>';
  }

  function item(f, n, more = '') {
    const tag = f.keys.length && !more ? 'button' : 'div';
    return `<li><${tag} class="kb-item"${tag === 'button' ? ` type="button" aria-pressed="false" data-finding="${n}"` : ''}><span class="kb-no ${f.level}">${n + 1}</span><span>${f.level === 'error' ? 'Error: ' : ''}${esc(f.text)}</span>${f.reason ? `<span class="kb-why">Known: ${esc(f.reason)}</span>` : ''}${more}</${tag}></li>`;
  }

  function one(layout, width) {
    const phone = width < 700;
    const room = width - (phone ? 36 : 56) - 78; // the sheet's padding and the rulers
    const unit = Math.max(50, Math.min(72, Math.floor(room / layout.size[0])));
    const found = of(layout.id);
    const keys = layout.keys.map(keyOf);
    const lamps = keys.length;
    const caps = new Set(keys.filter((k) => !/^Grid/.test(k.id)).map((k) => (isLight(k) ? 'Space' : k.id))).size;
    const fact = (name, value, fig = '') => `<div><dt>${name}</dt><dd class="${fig}">${value}</dd></div>`;
    view.innerHTML = `
      <section class="sheet kb-sheet" aria-labelledby="kb-name">
        <div class="kb-scroll">${draw(layout, unit, { full: true, marks: found })}</div>
        <div class="kb-read" aria-live="polite"></div>
        <div class="kb-block">
          <div>
            <h2 id="kb-name">${esc(nameOf(layout))}</h2>
            <dl>
              ${fact('Checked on a real board', layout.verified ? `<span class="kb-tick">${TICK}Yes</span>` : 'Not yet')}
              ${fact('Keys', caps, 'fig')}${fact('Lights', lamps, 'fig')}
              ${layout.matrix ? fact('Matrix', `${layout.matrix[0]} by ${layout.matrix[1]}`, 'fig') : ''}
              ${fact('Layout id', esc(layout.id), 'fig')}
            </dl>
          </div>
          <a class="cap cap--small" id="kb-report" href="${esc(report(layout))}">Report a mistake</a>
        </div>
      </section>
      <section class="kb-found" aria-labelledby="kb-found-h">
        <h2 id="kb-found-h">What our check found</h2>
        ${found.length ? `<ol>${found.map((f, n) => item(f, n)).join('')}</ol>` : '<p>Nothing. No keys overlap, no cell is used twice, and the rows line up.</p>'}
      </section>
      <p class="kb-note">1 u is the width of a letter key, ${MM} mm. A matrix cell is the row and the column the keyboard uses for a key's light. Both count from 0.</p>`;

    const svg = $('.kb-draw', view);
    const groups = [...svg.querySelectorAll('.kb-key')];
    const choose = (id) => {
      picked = picked === id ? null : id;
      for (const g of groups) g.setAttribute('aria-pressed', String(g.dataset.key === picked));
      read(layout, picked);
      $('#kb-report').href = report(layout);
    };
    read(layout, picked);
    svg.addEventListener('pointerover', (e) => read(layout, e.target.closest('.kb-key')?.dataset.key ?? picked));
    svg.addEventListener('pointerleave', () => read(layout, picked));
    svg.addEventListener('click', (e) => { const g = e.target.closest('.kb-key'); if (g) choose(g.dataset.key); });
    svg.addEventListener('focusin', (e) => {
      const g = e.target.closest('.kb-key');
      for (const o of groups) o.setAttribute('tabindex', o === g ? '0' : '-1');
      read(layout, g?.dataset.key);
    });
    svg.addEventListener('focusout', () => read(layout, picked));
    svg.addEventListener('keydown', (e) => {
      const g = e.target.closest('.kb-key');
      const way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
      if (!g || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); choose(g.dataset.key); return; }
      if (!way) return;
      e.preventDefault();
      const next = neighbour(keys, keys[groups.indexOf(g)], way);
      if (next) groups[keys.indexOf(next)].focus();
    });
    for (const button of view.querySelectorAll('[data-finding]')) {
      const { keys: named } = found[button.dataset.finding];
      const light = (on) => { for (const g of groups) if (named.includes(g.dataset.key)) g.classList.toggle('is-lit', on); };
      const held = () => button.getAttribute('aria-pressed') === 'true';
      button.addEventListener('pointerenter', () => light(true));
      button.addEventListener('pointerleave', () => light(held()));
      button.addEventListener('click', () => {
        const on = !held();
        for (const b of view.querySelectorAll('[data-finding]')) b.setAttribute('aria-pressed', 'false');
        for (const g of groups) g.classList.remove('is-lit');
        button.setAttribute('aria-pressed', String(on));
        light(on);
        if (on) groups.find((g) => named.includes(g.dataset.key))?.scrollIntoView({ block: 'nearest', inline: 'center' });
      });
    }
  }

  /** The nearest key that way: the way itself counts, a step aside counts double. */
  function neighbour(keys, from, [dx, dy]) {
    const mid = (k) => [k.x + k.w / 2, k.y + k.h / 2];
    const [x, y] = mid(from);
    let best = null;
    let least = Infinity;
    for (const k of keys) {
      const [kx, ky] = mid(k);
      const along = (kx - x) * dx + (ky - y) * dy;
      const aside = Math.abs(dx ? ky - y : kx - x);
      if (k === from || along < 0.3 || (dx && aside > 0.8)) continue;
      const far = along + 2 * aside;
      if (far < least) [best, least] = [k, far];
    }
    return best;
  }

  // ---- all of them -------------------------------------------------------------------------------------------------------
  function all(width) {
    const widest = Math.max(...layouts.map((l) => l.size[0]));
    const detail = show.ids || show.cells;
    // the same scale for every board; two of the widest fit beside each other on a desktop
    const unit = detail ? Math.max(46, Math.min(64, (width - 4) / widest)) : width < 900 ? 0 : (width - 50) / (2 * widest);
    // on a phone the scale gives way: every board is as wide as it can be
    const unitOf = (l) => unit || Math.min(26, (width - 4) / l.size[0]);
    const models = [...new Set(layouts.map((l) => l.model))];
    const card = (l) => {
      const found = oddities(of(l.id));
      return `<a class="kb-card" href="#${esc(l.id)}" aria-label="${esc(nameOf(l))}">${draw(l, unitOf(l))}<p>${esc(variantOf(l))}${l.verified ? `<span class="kb-tick">${TICK}Checked on a real board</span>` : ''}${found ? `<span>${found}</span>` : ''}</p></a>`;
    };
    // what is said of several layouts in the same words is said once
    const groups = new Map();
    for (const f of findings) {
      const same = `${f.level}${f.text}${f.reason ?? ''}`;
      if (!groups.has(same)) groups.set(same, { f, ids: [] });
      groups.get(same).ids.push(f.layout);
    }
    const link = (id) => {
      const l = layouts.find((o) => o.id === id);
      return `<li>${l ? `<a href="#${esc(id)}">${esc(nameOf(l))}</a>` : esc(id)}</li>`;
    };
    view.innerHTML = `${models.map((m) => `<section class="kb-model"><h2>${esc(m)}</h2><div class="kb-row"${detail ? ' style="overflow-x:auto"' : ''}>${layouts.filter((l) => l.model === m).map(card).join('')}</div></section>`).join('')}
      <section class="kb-found" aria-labelledby="kb-found-h">
        <h2 id="kb-found-h">What our check found</h2>
        ${groups.size ? `<ol>${[...groups.values()].map(({ f, ids }, n) => item(f, n, `<ul>${ids.map(link).join('')}</ul>`)).join('')}</ol>` : '<p>Nothing. No keys overlap, no cell is used twice, and the rows line up.</p>'}
      </section>`;
  }

  // ---- the page ----------------------------------------------------------------------------------------------------------
  const chosen = () => layouts.find((l) => l.id === decodeURIComponent(location.hash.slice(1)));

  function render() {
    const layout = chosen();
    const width = view.clientWidth;
    drawnAt = width;
    $('#kb-model').value = layout?.model ?? '';
    const variants = layout ? layouts.filter((l) => l.model === layout.model) : [];
    const seg = $('#kb-variants');
    seg.hidden = variants.length < 2;
    const now = variants.map((l) => l.id).join();
    if (seg.dataset.of !== now) {
      seg.dataset.of = now;
      for (const old of seg.querySelectorAll('label')) old.remove();
      seg.insertAdjacentHTML('beforeend', variants.map((l) => `<label><input type="radio" name="variant" value="${esc(l.id)}"><span>${esc(l.variant.replace(', split space bar', ' split'))}</span></label>`).join(''));
    }
    for (const input of seg.querySelectorAll('input')) input.checked = input.value === layout?.id;
    if (!width) return; // not laid out yet: the observer below draws it
    if (layout) one(layout, width); else all(width);
  }

  function menu() {
    // as in nav.js, which would bring the site's whole engine along
    const button = $('#menu-toggle');
    const nav = $('.nav');
    if (!button) return;
    const set = (open) => {
      nav.toggleAttribute('data-open', open);
      button.setAttribute('aria-expanded', String(open));
    };
    button.addEventListener('click', () => set(!nav.hasAttribute('data-open')));
    addEventListener('pointerdown', (e) => { if (!nav.contains(e.target)) set(false); });
    addEventListener('keydown', (e) => {
      if (e.key !== 'Escape' || !nav.hasAttribute('data-open')) return;
      set(false);
      button.focus();
    });
  }

  async function start() {
    menu();
    try {
      const inside = $('#kb-data');
      const data = inside ? JSON.parse(inside.textContent) : await fetch('gen/keyboards.json').then((r) => { if (!r.ok) throw new Error(r.status); return r.json(); });
      ({ layouts, findings } = data);
      await document.fonts.load('600 14px "Hanken Grotesk"').catch(() => {}); // the labels are measured in it
    } catch {
      $('#kb-wait').textContent = 'The drawings could not be loaded. Reload the page to try again.';
      return;
    }
    const model = $('#kb-model');
    const names = [...new Set(layouts.map((l) => l.model))];
    model.innerHTML = `<option value="">All keyboards</option>${names.map((m) => `<option>${esc(m)}</option>`).join('')}`;
    const go = (id) => { location.hash = id; };
    model.addEventListener('change', () => {
      // the variant stays when the other model has it too
      const same = layouts.filter((l) => l.model === model.value);
      go((same.find((l) => l.variant === chosen()?.variant) ?? same[0])?.id ?? '');
    });
    $('#kb-variants').addEventListener('change', (e) => go(e.target.value));
    $('#kb-tools').addEventListener('submit', (e) => e.preventDefault());
    for (const chip of document.querySelectorAll('[data-show]')) {
      chip.addEventListener('click', () => {
        const on = (show[chip.dataset.show] = !show[chip.dataset.show]);
        chip.setAttribute('aria-pressed', String(on));
        render();
      });
    }
    let before = chosen();
    addEventListener('hashchange', () => {
      const layout = chosen();
      if (!layout && location.hash.length > 1) return; // a link within the page
      picked = null;
      render();
      // from the overview to a drawing: its place is at the top
      if (!before !== !layout) scrollTo({ top: 0, behavior: 'instant' });
      before = layout;
    });
    $('#kb-tools').hidden = false;
    render();
    new ResizeObserver(() => { if (Math.abs(view.clientWidth - drawnAt) > 1) render(); }).observe(view);
  }

  start();
})();
