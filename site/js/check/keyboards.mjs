// The drawings of all keyboard layouts (keyboards.html, js/keyboards.js): a keyboard can be picked, its drawing has the keys
// of its layout file, the address of a layout opens that one, and "Report a mistake" leads to an issue that names it.

import fs from 'node:fs';
import path from 'node:path';
import { base, check, none, openPage, scenario, siteDir } from './harness.mjs';

const ISSUES = 'https://github.com/NoxLoveYa/lampkey/issues/new';
const json = (file) => JSON.parse(fs.readFileSync(path.join(siteDir, 'gen', file), 'utf8'));
// what the page shows of the chosen layout; a key that takes no room is not drawn
const SHOWN = `({
  model: document.querySelector('#kb-model').value,
  variant: document.querySelector('#kb-variants input:checked')?.value ?? null,
  keys: [...document.querySelectorAll('.kb-draw .kb-key')].filter((g) => { const b = g.getBoundingClientRect(); return b.width > 0 && b.height > 0; }).map((g) => g.dataset.key),
  report: document.querySelector('#kb-report')?.href ?? '',
})`;

export async function keyboardChecks() {
  await scenario('keyboards', async () => {
    const { layouts } = json('keyboards.json');
    const several = (l) => layouts.filter((o) => o.model === l.model).length > 1;
    // not the first layout of its model, so that one shown by default does not pass
    const addressed = layouts.find((l, i) => layouts.slice(0, i).some((o) => o.model === l.model));
    // of another model; picking a model shows its first layout
    const picked = layouts.find((l) => l.model !== addressed.model);

    const shows = async (p, how, layout) => {
      // the sheet with the id and the drawing are written at once
      const there = await p.reaches(layout.id, `[...document.querySelectorAll('.kb-block dd')].some((d) => d.textContent === ${JSON.stringify(layout.id)})`, 30000);
      const seen = await p.ev(SHOWN);
      check(`keyboards: ${how} opens ${layout.id}`, there && seen.model === layout.model && (!several(layout) || seen.variant === layout.id), JSON.stringify({ model: seen.model, variant: seen.variant, url: await p.ev('location.href') }));
      const keys = json(`layouts/${layout.id}.json`).keys.map((k) => k.id);
      check(`keyboards: the drawing of ${layout.id} has the keys of its file`, JSON.stringify(seen.keys) === JSON.stringify(keys), `${seen.keys.length} of ${keys.length} drawn: ${seen.keys.join()}`);
      const to = URL.parse(seen.report);
      check(`keyboards: "Report a mistake" on ${layout.id} leads to a GitHub issue that names it`,
        !!to && to.origin + to.pathname === ISSUES && to.searchParams.get('title')?.includes(layout.id) && to.searchParams.get('body')?.includes(`Layout: ${layout.id}`), seen.report);
    };

    const p = await openPage(`${base}keyboards.html`);
    p.name = 'keyboards';
    const all = await p.reaches('the drawings', `!document.querySelector('#kb-tools').hidden && document.querySelectorAll('.kb-card .kb-draw').length === ${layouts.length}`, 30000);
    check(`keyboards: the page draws all ${layouts.length} layouts`, all, await p.ev(`document.querySelector('#kb-view').textContent.slice(0, 200)`));
    await p.ev(`(() => { const list = document.querySelector('#kb-model'); list.value = ${JSON.stringify(picked.model)}; list.dispatchEvent(new Event('change', { bubbles: true })); })()`);
    await shows(p, 'picking a keyboard', picked);
    none(p);
    await p.close();

    const q = await openPage(`${base}keyboards.html#${addressed.id}`);
    q.name = 'keyboards (address of a layout)';
    await shows(q, 'its address', addressed);
    none(q);
    await q.close();
  });
}
