// Checks the built lab page in headless Chromium and writes shot.png, shot-group.png, shot-large.png and
// shot-narrow.png next to this file.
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
    // When each canvas was drawn, on the clock of its animation frames.
    let frame = 0;
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (callback) => raf((now) => {
      frame = now;
      callback(now);
    });
    const clear = CanvasRenderingContext2D.prototype.clearRect;
    CanvasRenderingContext2D.prototype.clearRect = function (...args) {
      (this.canvas.draws ??= []).push(frame);
      return clear.apply(this, args);
    };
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
  assert.equal(total, await page.evaluate(() => DATA.presets.length));

  // The groups say what a look is made of, and every card lists its layers with the base as the ground.
  const groups = await page.$$eval('section h2', (h) => h.map((x) => x.textContent));
  assert.deepEqual(groups, ['Base only', 'Base + animated', 'Base + reactive', 'Base + both', 'Base + painted']);
  const wrong = await page.evaluate(() => cards.filter(({ node, preset }) => {
    const rows = [...node.querySelectorAll('.layer')];
    return rows.length !== preset.layers.length || rows.findIndex((r) => r.matches('.ground')) !== rows.length - 1;
  }).map((c) => c.preset.file));
  assert.deepEqual(wrong, []);

  // Only the cards on screen move, at 30 frames a second at most.
  const drawn = () => page.$$eval('.card canvas', (c) => [c[0].draws?.length ?? 0, c.at(-1).draws?.length ?? 0]);
  await page.waitForFunction(() => document.querySelector('.card canvas').draws?.length > 40);
  // Once: the board draws itself dark when it gets its size.
  assert.ok((await drawn())[1] <= 1, 'a card far off screen was animated');
  const [count, span] = await page.$eval('.card canvas', (c) => {
    const times = c.draws.slice(-30);
    return [times.length, times.at(-1) - times[0]];
  });
  assert.ok(span >= (count - 1) * 32, `${count} draws in ${span} ms is over 30 fps`);

  // The toolbar stays at the top.
  await page.evaluate(() => scrollTo(0, 3000));
  assert.equal(await page.$eval('.bar', (b) => b.getBoundingClientRect().top), 0);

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
  const counter = () => page.textContent('#counter');
  assert.equal(await counter(), `Keep 1 · Maybe 1 · Remove 1 · Undecided ${total - 3}`);
  const copied = async () => {
    await page.evaluate(() => { delete window.copied; });
    await page.click('#copy');
    await page.waitForFunction(() => window.copied !== undefined);
    const text = await page.evaluate(() => window.copied);
    assert.equal(await page.inputValue('#picks-text'), text);
    return text.split('\n');
  };
  assert.deepEqual(await copied(), [
    `Keep: ${files[0]}`,
    `Maybe: ${files[1]}`,
    `Remove: ${files[2]}`,
    `Undecided: ${files.slice(3).join(', ')}`,
    'Scenes kept: ',
    'Scenes removed: ',
  ]);

  // Picks name a scene whose own presets all have one verdict; one taken back and it is no longer whole.
  const [scene, own] = await page.evaluate(() => {
    const { id } = DATA.scenes[1];
    return [id, DATA.presets.filter((p) => p.scene === id && !p.shipped && !p.file.startsWith('stack-')).map((p) => p.file)];
  });
  for (const file of own) if (!(await pressed(file)).includes('remove')) await mark(file, 'remove');
  assert.equal((await copied())[5], `Scenes removed: ${scene}`);
  await mark(own[0], 'remove');
  assert.equal((await copied())[5], 'Scenes removed: ');
  await page.evaluate(() => { localStorage.clear(); });
  await page.reload();
  await page.waitForSelector('.card');
  await mark(files[1], 'maybe');

  const shown = () => page.$$eval('.card:not([hidden])', (c) => c.map((x) => x.dataset.file));
  await page.selectOption('#filter', 'maybe');
  assert.deepEqual(await shown(), [files[1]]);
  await page.selectOption('#filter', 'all');
  const of = {};
  for (const kind of ['base', 'animated', 'reactive', 'both', 'painted']) {
    await page.click(`[data-kind="${kind}"]`);
    of[kind] = await shown();
    assert.ok(of[kind].length > 0, kind);
  }
  assert.equal(Object.values(of).flat().length, total);
  await page.click('[data-kind="both"]');
  await allLit(page);
  await page.evaluate(() => scrollTo(0, 0));
  await frames(page, 90);
  await page.screenshot({ path: here('shot-group.png') });

  // A layer shows alone while pointed at, and stays when clicked; the whole look comes back after.
  await page.click('[data-kind="reactive"]');
  const card = `.card[data-file="${of.reactive[0]}"]`;
  const alone = (n) => page.waitForFunction(([s, i]) => {
    const rows = [...document.querySelectorAll(`${s} .layer`)];
    return rows.findIndex((r) => r.matches('.shown')) === i;
  }, [card, n]);
  await page.hover(`${card} .ground`);
  await alone(1);
  await page.hover('h1');
  await alone(-1);
  await page.click(`${card} .ground`);
  await page.hover('h1');
  await frames(page, 20); // longer than the pointer's rest
  await alone(1);
  await lit(page, await page.$(`${card} canvas`));
  await page.click(`${card} .ground`);
  await alone(-1);
  await page.click('[data-kind="all"]');

  // By keyboard: arrows go from card to card, a letter gives the verdict and goes on, again takes it back.
  const at = () => page.evaluate(() => document.activeElement.closest('.card')?.dataset.file);
  await page.evaluate(() => { document.activeElement.blur(); scrollTo(0, 0); });
  await page.keyboard.press('ArrowDown');
  assert.equal(await at(), files[0]);
  await page.keyboard.press('ArrowRight');
  assert.equal(await at(), files[1]);
  await page.keyboard.press('k');
  assert.deepEqual(await pressed(files[1]), ['keep']);
  assert.equal(await at(), files[2]);
  await page.keyboard.press('r');
  assert.deepEqual(await pressed(files[2]), ['remove']);
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('r');
  assert.deepEqual(await pressed(files[2]), []);
  assert.equal(await at(), files[2]);
  await page.keyboard.press('ArrowDown');
  const below = await at();
  assert.ok(files.indexOf(below) > 2);
  await page.keyboard.press('ArrowUp');
  assert.equal(await at(), files[2]);
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('k'); // taken back, for what follows

  // The large view: opened from the keyboard, typed on, stepped through.
  await page.focus(`.card[data-file="${files[0]}"] h3 button`);
  await page.keyboard.press('Enter');
  await page.waitForSelector('#large[open] canvas');
  const title = () => page.textContent('#large-name');
  const names = await page.$$eval('.card h3', (h) => h.map((x) => x.textContent));
  assert.equal(await title(), names[0]);
  assert.ok(await page.isDisabled('#previous'));
  await page.keyboard.press('PageDown');
  assert.equal(await title(), names[1]);
  await page.keyboard.press('ArrowRight'); // the scene's, not the view's
  assert.equal(await title(), names[1]);
  await page.keyboard.press('PageUp');
  assert.equal(await title(), names[0]);
  await page.keyboard.press('PageUp');
  assert.equal(await title(), names[0]);
  await page.click('#next');
  assert.equal(await title(), names[1]);
  // The verdict is given here, and the keys stay with the board after a click.
  await page.click('#large [data-verdict="keep"]');
  assert.deepEqual(await pressed(files[1]), ['keep']);
  assert.equal(await page.evaluate(() => document.activeElement.id), 'large-board');
  await page.click('#previous');
  assert.equal(await title(), names[0]);
  // All of them, without closing.
  for (let i = 1; i < total; i++) {
    await page.keyboard.press('PageDown');
    assert.equal(await title(), names[i]);
  }
  assert.equal(await page.textContent('#large-place'), `${total} of ${total}`);
  assert.ok(await page.isDisabled('#next'));
  await lit(page, await page.$('#large canvas'));
  await page.screenshot({ path: here('shot-large.png') });
  await page.keyboard.press('Escape');
  await page.waitForSelector('#large[open]', { state: 'detached' });
  await page.waitForFunction((file) => document.activeElement.dataset.file === file, files.at(-1));

  // Under a filter the view steps through what the page shows.
  await page.click('[data-kind="reactive"]');
  await page.click(`.card[data-file="${of.reactive[0]}"] h3 button`);
  assert.equal(await page.textContent('#large-place'), `1 of ${of.reactive.length}`);
  await page.click('#large-board', { position: { x: 2, y: 2 } });
  await page.keyboard.down('KeyG');
  await lit(page, await page.$('#large canvas'));
  await page.keyboard.up('KeyG');
  await page.click('#close');
  await page.click('[data-kind="all"]');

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

  // A narrow window has nothing beyond its edge.
  const narrow = await open(browser, { viewport: { width: 390, height: 844 } });
  assert.ok(await narrow.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await narrow.page.click('[data-kind="both"]');
  await lit(narrow.page, await narrow.page.$('.card:not([hidden]) canvas'));
  await narrow.page.screenshot({ path: here('shot-narrow.png') });
  assert.deepEqual(narrow.problems, []);
  await narrow.context.close();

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

  console.log(`ok: ${total} cards lit on every board, verdicts kept and copied, ${total} stepped through\n${shot}`);
} finally {
  await browser.close();
}
