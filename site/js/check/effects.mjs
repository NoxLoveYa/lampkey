// The settings of effects on the Effects page: drawn from gen/effects.json alone, sent to the engine only where they
// differ from their default. With SITE_SHOTS=<folder> it also saves pictures of the page to look at.

import fs from 'node:fs';
import path from 'node:path';
import { loadEngine } from '../engine.js';
import { base, check, none, openPage, scenario, siteDir } from './harness.mjs';

const SHOTS = process.env.SITE_SHOTS;
const read = (file) => fs.readFileSync(path.join(siteDir, file), 'utf8');
const layer = (id) => JSON.stringify(`"layers":[{"name":"${id}"`);
const BUTTON = `document.querySelector('.tune__more')`;
const OPEN = `document.querySelector('.tune').hasAttribute('data-settings')`;
const ROWS = `[...document.querySelectorAll('.dial')].map((d) => d.dataset.dial)`;
const WIDE = `document.documentElement.scrollWidth - innerWidth`;
const TALL = `document.documentElement.scrollHeight - innerHeight`;

/** What a page shows of effect `id`: the file the engine plays, its settings and its picture. */
function looking(p, id) {
  const text = () => p.ev(`__site.textOf(${layer(id)}).at(-1)`);
  return {
    text,
    file: async () => JSON.parse(await text()),
    settings: async () => JSON.parse(await text()).layers[0].effect.settings,
    picture: () => p.ev(`__site.pictureOf(${layer(id)}).at(-1)`),
  };
}

const pick = (p, id) => p.ev(`(document.querySelector('input[name="effect"][value="${id}"]') ?? document.querySelector('#effects-more .lb__opt[data-id="${id}"]')).click()`);
const slide = (p, dial, value) => p.ev(`(() => { const i = document.querySelector('.dial[data-dial="${dial}"] input'); i.value = ${value}; i.dispatchEvent(new Event('input', { bubbles: true })); return +i.value; })()`);
const shown = (p, dial) => p.ev(`document.querySelector('.dial[data-dial="${dial}"] output').textContent`);
const reset = (p, dial) => p.ev(`document.querySelector('.dial[data-dial="${dial}"] .dial__reset').click()`);

async function onEffects(p) {
  await p.waitFor('the list', `!document.querySelector('#effects-more').hidden && __site.textOf('"layers":[{').length > 0`);
  await p.settled();
}

async function shot(p, name) {
  if (!SHOTS) return;
  await p.settled();
  await p.ev(`new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))`);
  const { result: { data } } = await p.send('Page.captureScreenshot', { format: 'png' });
  fs.mkdirSync(SHOTS, { recursive: true });
  fs.writeFileSync(path.join(SHOTS, `${name}.png`), Buffer.from(data, 'base64'));
}

export async function effectSettingsChecks() {
  const { effects, basics } = JSON.parse(read('gen/effects.json'));
  const all = [...Object.entries(basics).map(([id, settings]) => ({ id, settings })), ...effects];

  await scenario('effect settings', async () => {
    const p = await openPage(`${base}effects.html`, { reduced: true, viewport: [1280, 720] });
    p.name = 'effects (settings)';
    await onEffects(p);
    await pick(p, 'paint'); // never has settings
    check('effects: an effect without settings has no control for them', await p.ev(`${BUTTON}.offsetParent === null && !document.querySelector('.dial')`));

    await pick(p, 'tide');
    const tide = looking(p, 'tide');
    const usual = await tide.text();
    const still = await tide.picture();
    check('effects: an effect with settings offers them, closed, and sends none', await p.ev(`${BUTTON}.offsetParent !== null && !${OPEN}`) && JSON.parse(usual).schema === 4 && !(await tide.settings()));
    check('effects: nothing scrolls with the settings closed', (await p.ev(TALL)) <= 0 && (await p.ev(WIDE)) <= 0, `${await p.ev(TALL)} px`);
    await shot(p, 'desktop-tide');
    await p.ev(`${BUTTON}.click()`);
    const tides = effects.find((e) => e.id === 'tide').settings;
    check('effects: opened, one row for each setting, the focus on the first', await p.ev(`${OPEN} && document.activeElement === document.querySelector('.dial input') && document.querySelector('.dials__head button').disabled`)
      && JSON.stringify(await p.ev(ROWS)) === JSON.stringify(tides.map((d) => d.id))
      && JSON.stringify(await p.ev(`[...document.querySelectorAll('.dial__name')].map((n) => n.textContent)`)) === JSON.stringify(tides.map((d) => d.label)));
    check('effects: nothing scrolls with the settings open', (await p.ev(TALL)) <= 0 && (await p.ev(WIDE)) <= 0, `${await p.ev(TALL)} px`);
    await shot(p, 'desktop-tide-settings');
    check('effects: no rest is written without decimals', (await shown(p, 'rest_low')) === '0 s', await shown(p, 'rest_low'));
    await pick(p, 'zip');
    check('effects: whole steps are written without decimals', (await shown(p, 'reach')) === '15 keys', await shown(p, 'reach'));
    await pick(p, 'tide');
    await p.ev(`${BUTTON}.click()`); // picked again, it is closed

    // what the file the page sends draws over 20 s: a rest does not show in the first still picture
    const engine = await loadEngine(path.join(siteDir, 'gen/effects.wasm'));
    const board = read('gen/layouts/generic/ansi-full.json');
    const film = (text) => {
      const preview = engine.preview(text, board);
      const frames = [];
      for (let t = 0; t <= 20000; t += 250) frames.push(Buffer.from(preview.render(t)).toString('base64'));
      preview.free();
      return frames.join();
    };
    const usualFilm = film(usual);
    for (const [dial, value] of [['rest_low', 3], ['rest_high', 3], ['high', 50]]) {
      await slide(p, dial, value);
      const file = await tide.file();
      check(`effects: ${dial} goes to the engine in a schema 5 file and changes what is drawn`, file.schema === 5 && JSON.stringify(file.layers[0].effect.settings) === JSON.stringify({ [dial]: value }) && film(await tide.text()) !== usualFilm, JSON.stringify(file));
      if (dial === 'high') check('effects: the highest point changes the picture on the board', (await tide.picture()) !== still);
      await reset(p, dial);
      check(`effects: ${dial} back to its default leaves the file without settings`, (await tide.file()).schema === 4 && !(await tide.settings()) && await p.ev(`document.activeElement === document.querySelector('.dial[data-dial="${dial}"] input')`));
    }

    await slide(p, 'high', 50);
    await slide(p, 'low', 60); // 20 under the highest point at least
    const up = await tide.settings();
    check('effects: the lowest point pushes the highest along', up.low === 60 && up.high === 80 && (await shown(p, 'high')) === '80%', JSON.stringify(up));
    await slide(p, 'high', 40);
    const down = await tide.settings();
    check('effects: the highest point pushes the lowest along', down.low === 20 && down.high === 40 && (await shown(p, 'low')) === '20%', JSON.stringify(down));
    await slide(p, 'rest_low', 3);
    check('effects: a changed value is shown and said', (await shown(p, 'rest_low')) === '3.0 s' && await p.ev(`document.querySelector('#dial-rest_low').getAttribute('aria-valuetext') === '3 seconds'`));
    await shot(p, 'desktop-tide-changed');
    await p.ev(`document.querySelectorAll('.dials__head button')[0].click()`);
    check('effects: reset all brings back the usual picture', (await tide.text()) === usual && (await tide.picture()) === still && await p.ev(`document.querySelectorAll('.dial__reset:not([data-idle])').length === 0`));

    await p.ev(`document.querySelector('#dial-rest_low').focus()`);
    await p.named('ArrowRight');
    check('effects: an arrow key steps a setting', (await tide.settings())?.rest_low === 0.5, JSON.stringify(await tide.settings()));
    await p.named('Escape');
    check('effects: Escape closes the settings and keeps them', await p.ev(`!${OPEN} && document.activeElement === ${BUTTON}`) && (await tide.settings()).rest_low === 0.5);
    await p.ev(`${BUTTON}.click()`);
    await p.ev(`document.querySelectorAll('.dials__head button')[1].click()`);
    check('effects: Close closes the settings', await p.ev(`!${OPEN} && document.activeElement === ${BUTTON}`));
    await pick(p, 'wave');
    await pick(p, 'tide');
    check('effects: an effect picked again has its defaults', !(await tide.settings()));

    // every setting of every effect, at both ends: the page sends nothing the engine refuses
    const wrong = [];
    for (const { id, settings } of all.filter((e) => e.settings.length)) {
      await pick(p, id);
      const look = looking(p, id);
      if (JSON.stringify(await p.ev(ROWS)) !== JSON.stringify(settings.map((d) => d.id)) || (await look.settings())) wrong.push(`${id}: rows`);
      const written = await p.ev(`[...document.querySelectorAll('.dial output')].map((o) => parseFloat(o.textContent))`);
      const defaults = settings.filter((d) => d.unit !== 'choice').map((d) => d.default);
      if (JSON.stringify(written) !== JSON.stringify(defaults)) wrong.push(`${id}: ${written} shown for the defaults ${defaults}`);
      for (const end of ['max', 'min']) {
        for (const dial of settings) {
          if (dial.unit === 'choice') await p.ev(`document.querySelector('.dial[data-dial="${dial.id}"] input[value="${end === 'max' ? dial.max : dial.min}"]').click()`);
          else await slide(p, dial.id, dial[end]);
          const refused = engine.validate(await look.text());
          if (refused) wrong.push(`${id}.${dial.id} at its ${end}: ${refused}`);
          if (dial.unit === 'choice' && end === 'max' && (await look.settings())?.[dial.id] !== dial.max) wrong.push(`${id}.${dial.id}: the choice is not sent`);
        }
      }
    }
    check('effects: every setting of every effect goes to the engine as it takes it', wrong.length === 0, wrong.join('; '));
    none(p);
    await p.close();
  });

  await scenario('effect settings on a phone', async () => {
    const p = await openPage(`${base}effects.html`, { reduced: true, viewport: [390, 844] });
    p.name = 'effects (settings, phone)';
    await onEffects(p);
    await pick(p, 'tide');
    await shot(p, 'phone-tide');
    /** Opens the settings of effect `id` and says what does not fit, or null. */
    const misfit = async (id) => {
      await pick(p, id);
      await p.ev(`${OPEN} || ${BUTTON}.click()`);
      const out = await p.ev(`(() => { const sheet = document.querySelector('.tune').getBoundingClientRect(); return [...document.querySelectorAll('.dials button, .dials input, .dials output, .dial__name, .dial .seg span')].filter((e) => { const b = e.getBoundingClientRect(); return b.left < sheet.left || b.right > sheet.right || e.scrollWidth > e.clientWidth + 1; }).length; })()`);
      const head = await p.ev(`[...document.querySelectorAll('.dials__head button')].map((b) => { const r = b.getBoundingClientRect(); return Math.round(r.top + r.height / 2); })`);
      const sliders = await p.ev(`[...document.querySelectorAll('.dial input[type="range"]')].map((i) => i.getBoundingClientRect().width)`);
      const side = await p.ev(WIDE);
      const fits = side <= 0 && out === 0 && sliders.every((w) => w >= 64) && Math.abs(head[0] - head[1]) <= 2;
      return fits ? null : `${id}: ${side} px sideways, ${out} controls outside, sliders ${Math.min(...sliders)} px`;
    };
    const set = all.filter((e) => e.settings.length);
    const choices = (e) => Math.max(0, ...e.settings.map((d) => d.choices?.join('').length ?? 0));
    const widest = set.reduce((a, e) => (choices(e) > choices(a) ? e : a)).id; // the longest row of choices
    for (const width of [390, 320]) {
      await p.resize(width, 844);
      for (const id of new Set(['tide', widest])) {
        const wrong = await misfit(id);
        check(`effects: the settings of ${id} fit a ${width} px wide phone`, !wrong, wrong);
        await p.ev(`document.querySelector('.tune').scrollIntoView({ block: 'start', behavior: 'instant' })`);
        await shot(p, `phone-${width}-${id}-settings`);
      }
    }
    const misfits = [];
    for (const { id } of set) {
      const wrong = await misfit(id);
      if (wrong) misfits.push(wrong);
    }
    check(`effects: the settings of all ${set.length} effects that have some fit a 320 px wide phone`, misfits.length === 0, misfits.join('; '));
    none(p);
    await p.close();
  });
}
