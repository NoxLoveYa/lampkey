// Checks the built lab page in headless Chromium and writes shot.png next to this file.
//
//   cargo xtask fx-lab && node mockup/fx-lab/check.mjs
//
// Needs Playwright with its Chromium: resolvable from here, or PLAYWRIGHT=<folder of the `playwright` package>.

import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = (name) => fileURLToPath(new URL(name, import.meta.url));
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT || 'playwright');
const page_url = pathToFileURL(here('index.html')).href;
const shot = here('shot.png');

// Every wait is on the page's state, with room for a busy machine.
const TIMEOUT = 30_000;

/** A page that records what it must not do: errors, and requests beyond the file itself. */
async function open(browser, options = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, ...options });
  context.setDefaultTimeout(TIMEOUT);
  await context.addInitScript(() => {
    // The clipboard of a headless page is not ours to read: keep what it is given.
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: async (text) => { window.copied = text; } },
    });
  });
  const page = await context.newPage();
  const problems = [];
  page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(m.text()); });
  page.on('pageerror', (e) => problems.push(e.message));
  page.on('request', (r) => { if (r.url() !== page_url) problems.push(`request: ${r.url()}`); });
  await page.goto(page_url);
  await page.waitForSelector('.card');
  return { context, page, problems };
}

/** Waits until the canvas was drawn with at least one key lit. */
const lit = (page, canvas) => page.waitForFunction((c) => Number(c.dataset.lit) > 0, canvas);

/** Scrolls every shown card into view and waits for its light. */
async function allLit(page) {
  const canvases = await page.$$('.card:not([hidden]) canvas');
  for (const canvas of canvases) {
    await canvas.scrollIntoViewIfNeeded();
    await lit(page, canvas);
  }
  return canvases.length;
}

const image = (page, selector) => page.$eval(selector, (c) => c.toDataURL());
const frames = (page, n) => page.evaluate((count) => new Promise((done) => {
  const next = (left) => (left ? requestAnimationFrame(() => next(left - 1)) : done());
  next(count);
}), n);

const browser = await chromium.launch();
try {
  const { context, page, problems } = await open(browser);
  const total = await page.$$eval('.card', (c) => c.length);
  assert.ok(total >= 6, `${total} cards`);
  assert.equal(await allLit(page), total);
  await page.evaluate(() => scrollTo(0, 0));

  // Verdicts: set, kept over a reload, filtered by, and copied out.
  const files = await page.$$eval('.card', (cards) => cards.map((c) => c.dataset.file));
  const mark = (file, verdict) => page.click(`.card [data-file="${file}"][data-verdict="${verdict}"]`);
  await mark(files[0], 'keep');
  await mark(files[1], 'maybe');
  await mark(files[2], 'remove');
  await mark(files[3], 'keep');
  await mark(files[3], 'keep'); // a second press takes it back
  await page.reload();
  await page.waitForSelector('.card');
  const pressed = (file) => page.$$eval(`.card [data-file="${file}"][aria-pressed="true"]`, (b) => b.map((x) => x.dataset.verdict));
  assert.deepEqual(await pressed(files[0]), ['keep']);
  assert.deepEqual(await pressed(files[2]), ['remove']);
  assert.deepEqual(await pressed(files[3]), []);
  const counter = `Keep 1 · Maybe 1 · Remove 1 · Undecided ${total - 3}`;
  assert.equal(await page.textContent('#counter'), counter);
  await page.click('#copy');
  const wanted = `Keep: ${files[0]}\nMaybe: ${files[1]}\nRemove: ${files[2]}\nUndecided: ${files.slice(3).join(', ')}`;
  await page.waitForFunction(() => window.copied !== undefined);
  assert.equal(await page.evaluate(() => window.copied), wanted);
  assert.equal(await page.inputValue('#picks-text'), wanted);

  const shown = () => page.$$eval('.card:not([hidden])', (c) => c.map((x) => x.dataset.file));
  await page.selectOption('#filter', 'remove');
  assert.deepEqual(await shown(), [files[2]]);
  await page.selectOption('#filter', 'all');
  await page.click('[data-kind="reactive"]');
  const reactive = await shown();
  assert.ok(reactive.length > 0 && reactive.length < total);
  await page.click('[data-kind="ambient"]');
  assert.equal((await shown()).length, total - reactive.length);
  await page.click('[data-kind="all"]');

  // The large view: opened from the keyboard, typed on.
  const name = `.card[data-file="${reactive[0]}"] h3 button`;
  await page.focus(name);
  await page.keyboard.press('Enter');
  await page.waitForSelector('#large[open] canvas');
  await page.click('#large-board', { position: { x: 2, y: 2 } });
  await page.keyboard.down('KeyG');
  await lit(page, await page.$('#large canvas'));
  await page.keyboard.up('KeyG');
  await page.keyboard.press('Escape');
  await page.waitForSelector('#large[open]', { state: 'detached' });

  // Every board draws every card.
  for (const board of await page.$$eval('#board option', (o) => o.map((x) => x.value))) {
    await page.selectOption('#board', board);
    assert.equal(await allLit(page), total, board);
  }
  await page.selectOption('#board', '60he-plus-ansi');
  await page.evaluate(() => scrollTo(0, 0));
  await allLit(page);
  await page.evaluate(() => scrollTo(0, 0));
  await frames(page, 30);
  await page.screenshot({ path: shot, fullPage: true });
  assert.deepEqual(problems, []);
  await context.close();

  // Reduced motion starts paused: stills that are lit and do not move until a key is pressed.
  const calm = await open(browser, { reducedMotion: 'reduce' });
  assert.equal(await calm.page.textContent('#pause'), 'Play');
  await allLit(calm.page);
  await calm.page.evaluate(() => scrollTo(0, 0));
  const first = '.card canvas';
  const still = await image(calm.page, first);
  await frames(calm.page, 20);
  assert.equal(await image(calm.page, first), still);
  await calm.page.click('#pause');
  await calm.page.waitForFunction(([s, was]) => document.querySelector(s).toDataURL() !== was, [first, still]);
  assert.deepEqual(calm.problems, []);
  await calm.context.close();

  console.log(`ok: ${total} cards lit on every board, verdicts kept and copied\n${shot}`);
} finally {
  await browser.close();
}
