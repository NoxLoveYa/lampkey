// Checks the built lab page in headless Chromium and writes shot.png, shot-stacks.png and shot-large.png next to
// this file.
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

  // The groups come in the order of the scenes, the stacks last.
  const groups = await page.$$eval('section h2', (h) => h.map((x) => x.firstChild.textContent));
  const scenes = await page.evaluate(() => DATA.scenes.map((s) => s.label));
  assert.deepEqual(groups, [...scenes, 'Stacks']);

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

  // Keep all and Remove all give every preset of a scene one verdict, and picks name the whole scene.
  const group = (n) => page.$$eval(`section:nth-child(${n}) .card`, (c) => c.map((x) => x.dataset.file));
  const [second, third] = [await group(2), await group(3)];
  const [second_id, third_id] = await page.evaluate(() => [DATA.scenes[1].id, DATA.scenes[2].id]);
  await page.click('section:nth-child(2) [data-all="keep"]');
  await page.click('section:nth-child(3) [data-all="remove"]');
  await page.click('section:nth-child(3) [data-all="remove"]'); // sets, does not take back
  for (const file of second) assert.deepEqual(await pressed(file), ['keep']);
  for (const file of third) assert.deepEqual(await pressed(file), ['remove']);
  const whole = (await copied()).slice(4);
  assert.ok(whole[0].startsWith('Scenes kept: ') && whole[0].includes(second_id), whole[0]);
  assert.ok(whole[1].startsWith('Scenes removed: ') && whole[1].includes(third_id), whole[1]);
  // One preset taken back: the scene is no longer removed as a whole.
  await mark(third[0], 'remove');
  assert.ok(!(await copied())[5].includes(third_id));

  const shown = () => page.$$eval('.card:not([hidden])', (c) => c.map((x) => x.dataset.file));
  await page.selectOption('#filter', 'maybe');
  assert.deepEqual(await shown(), [files[1]]);
  await page.selectOption('#filter', 'all');
  const of = {};
  for (const kind of ['ambient', 'reactive', 'stacks']) {
    await page.click(`[data-kind="${kind}"]`);
    of[kind] = await shown();
    assert.ok(of[kind].length > 0, kind);
  }
  assert.equal(of.ambient.length + of.reactive.length + of.stacks.length, total);
  assert.ok(of.stacks.every((f) => f.startsWith('stack-')) && of.stacks.length >= 17);
  await allLit(page);
  await page.evaluate(() => scrollTo(0, 0));
  await frames(page, 90);
  await page.screenshot({ path: here('shot-stacks.png') });
  await page.click('[data-kind="all"]');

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
