'use strict';
// The page: cards grouped by what they are made of, the large view, verdicts.

const DATA = JSON.parse(document.getElementById('data').textContent);
const STORE = 'led-setter-fx-lab';
const VERDICTS = [['keep', 'Keep'], ['maybe', 'Maybe'], ['remove', 'Remove']];
/** After a press by hand a card stops typing by itself this long, and a paused card runs this long. */
const HAND_MS = 4000;
/** 30 frames a second at most, less a little for a screen whose refresh is not a multiple of it. */
const FRAME_MS = 1000 / 30 - 0.5;
/** A layer shown alone has already run this long. */
const WARM_MS = 3000;

const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
};

let engine;
let boardData = DATA.boards[0];
let layout = JSON.parse(boardData.text);
let paused = matchMedia('(prefers-reduced-motion: reduce)').matches;
let kind = 'all';
let large = null; // the large view while it is open: its card and player
const cards = []; // in page order

// ---- Verdicts ----

let verdicts = {};
try {
  verdicts = JSON.parse(localStorage.getItem(STORE)) ?? {};
} catch { /* no storage, or not ours: start empty */ }

const verdictOf = (file) => (VERDICTS.some(([v]) => v === verdicts[file]) ? verdicts[file] : 'undecided');

function setVerdict(file, verdict) {
  if (verdicts[file] === verdict) delete verdicts[file];
  else verdicts[file] = verdict;
  saveVerdicts();
}

function saveVerdicts() {
  try {
    localStorage.setItem(STORE, JSON.stringify(verdicts));
  } catch { /* kept for this visit only */ }
  showVerdicts();
}

function verdictButtons(preset) {
  const group = el('div', { className: 'verdict' });
  group.setAttribute('role', 'group');
  group.setAttribute('aria-label', `Verdict for ${preset.name}`);
  for (const [value, label] of VERDICTS) {
    const button = el('button', { type: 'button', textContent: label, onclick: () => setVerdict(preset.file, value) });
    button.dataset.file = preset.file;
    button.dataset.verdict = value;
    group.append(button);
  }
  return group;
}

function showVerdicts() {
  for (const b of document.querySelectorAll('[data-verdict]')) {
    b.setAttribute('aria-pressed', String(verdictOf(b.dataset.file) === b.dataset.verdict));
  }
  for (const card of cards) card.node.dataset.pick = verdictOf(card.preset.file);
  const count = (v) => DATA.presets.filter((p) => verdictOf(p.file) === v).length;
  $('counter').textContent = [...VERDICTS, ['undecided', 'Undecided']].map(([v, label]) => `${label} ${count(v)}`).join(' · ');
}

// A scene is kept or removed as a whole when every one of its own presets is: not a `stack-`, nor what the app ships.
const wholeScenes = (verdict) => DATA.scenes.filter((scene) => {
  const own = cards.filter(({ preset: p }) => p.scene === scene.id && !p.shipped && !p.file.startsWith('stack-'));
  return own.length && own.every((c) => verdictOf(c.preset.file) === verdict);
}).map((scene) => scene.id);

const picks = () => [
  ...[...VERDICTS, ['undecided', 'Undecided']]
    .map(([v, label]) => `${label}: ${cards.filter((c) => verdictOf(c.preset.file) === v).map((c) => c.preset.file).join(', ')}`),
  `Scenes kept: ${wholeScenes('keep').join(', ')}`,
  `Scenes removed: ${wholeScenes('remove').join(', ')}`,
].join('\n');

async function copyPicks() {
  const text = picks();
  $('picks').hidden = false;
  $('picks-text').value = text;
  try {
    await navigator.clipboard.writeText(text);
    $('picks-state').textContent = 'Copied.';
  } catch {
    $('picks-state').textContent = 'The browser refused the clipboard: copy the text below.';
    $('picks-text').select();
  }
}

// ---- A preset playing on a board ----

function createPlayer(preset, legends) {
  const board = createBoard(layout, `${preset.name} on ${boardData.name}`, legends);
  const typist = createTypist(layout);
  const down = new Set();
  const file = JSON.parse(preset.text);
  // Painted keys name the keys of the board they were made on.
  const madeOn = DATA.boards.find((b) => file.layout?.id === `wooting/${b.id}`)?.text;
  let mix = null; // the whole look
  let only = null; // the layer shown alone, or null
  let alone = null; // its preview
  let ms = 0; // the player's own clock: it only runs while the player does
  let handUntil = 0;
  let error = null;

  function press(key, isDown) {
    if (isDown === down.has(key)) return;
    mix.press(key, isDown);
    alone?.press(key, isDown);
    isDown ? down.add(key) : down.delete(key);
  }

  function ready() {
    if (!mix || mix.stale) {
      mix = engine.preview(preset.text, boardData.text, madeOn);
      alone = null;
      down.clear();
      ms = handUntil = 0;
      mix.render(0);
    }
    if (only !== null && !alone) {
      // At full strength: there is nothing below it to mix with.
      const { blend, opacity, ...layer } = file.layers[only];
      alone = engine.preview(JSON.stringify({ ...file, kind: 'profile', layers: [layer] }), boardData.text, madeOn);
      for (let t = Math.max(0, ms - WARM_MS); t < ms; t += 30) alone.render(t);
    }
  }

  function render() {
    const all = mix.render(ms); // runs on behind a layer shown alone, so it comes back where it would be
    return alone ? alone.render(ms) : all;
  }

  // Never lets a broken look take the page down: it says so on the card.
  function guard(fn) {
    if (error) return;
    try {
      ready();
      fn();
    } catch (e) {
      error = e;
      board.canvas.after(el('p', { className: 'error', textContent: `This preset failed: ${e.message}` }));
    }
  }

  const player = {
    board,
    /** When a press by hand last asked a paused player to run. */
    liveUntil: 0,
    /** Shows layer `i` alone, or the whole look for null. */
    show(i) {
      if (only === i) return;
      only = i;
      alone?.free();
      alone = null;
      if (paused) player.still();
    },
    frame(dt) {
      guard(() => {
        ms += dt;
        if (mix.needsInput && !paused && ms >= handUntil) {
          for (const e of typist(ms)) press(e.key, e.down);
        }
        board.draw(render(), down);
      });
    },
    /** A telling moment, for a player that does not move. */
    still() {
      player.free();
      guard(() => {
        const keys = ['KeyS', 'KeyK'].map((id) => layout.keys.findIndex((k) => k.id === id));
        const end = mix.needsInput ? 700 : 3000;
        let rgb;
        while (ms < end) {
          ms += 30;
          if (mix.needsInput && (ms === 420 || ms === 510)) press(keys[ms === 420 ? 0 : 1], true);
          rgb = render();
        }
        board.draw(rgb, down);
      });
    },
    hand(key, isDown) {
      if (key < 0) return;
      guard(() => {
        // A hand takes over: what the typist still holds comes up.
        if (ms >= handUntil) for (const held of [...down]) press(held, false);
        handUntil = ms + HAND_MS;
        player.liveUntil = performance.now() + HAND_MS;
        press(key, isDown);
      });
    },
    release() {
      guard(() => {
        for (const held of [...down]) press(held, false);
      });
    },
    free() {
      mix?.free();
      alone?.free();
      mix = alone = null;
      ms = handUntil = 0;
      down.clear();
    },
  };

  // A click or touch on a key presses it for as long as it is held.
  let pointed = -1;
  board.canvas.addEventListener('pointerdown', (event) => {
    pointed = board.hit(event);
    if (pointed >= 0) {
      board.canvas.setPointerCapture(event.pointerId);
      player.hand(pointed, true);
    }
  });
  for (const type of ['pointerup', 'pointercancel']) {
    board.canvas.addEventListener(type, () => {
      player.hand(pointed, false);
      pointed = -1;
    });
  }
  return player;
}

// ---- Cards ----

const onScreen = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    const card = cards.find((c) => c.node === entry.target);
    if (!card) continue;
    card.visible = entry.isIntersecting;
    if (card.visible && paused && !card.drawn) {
      card.player.still();
      card.drawn = true;
    }
  }
}, { rootMargin: '80px' });

function createCard(preset) {
  const player = createPlayer(preset, false);
  const open = el('button', { type: 'button', textContent: preset.name, title: 'Open large', onclick: () => openLarge(card) });
  const title = el('div', { className: 'title' }, el('h3', {}, open));
  if (preset.shipped) title.append(el('span', { textContent: 'In the app today' }));
  const node = el('article', { className: 'card', tabIndex: -1 },
    player.board.canvas,
    title,
    el('p', { className: 'about', textContent: preset.description ?? '' }),
    layerList(preset, player),
    verdictButtons(preset));
  node.dataset.file = preset.file;
  const card = { preset, kind: kindOf(preset), node, player, visible: false, drawn: false };
  const reactive = preset.layers.some((l) => l.role === 'reactive');
  // Off a key the board opens large; on a key it presses, or opens when nothing answers to keys.
  player.board.canvas.addEventListener('click', (event) => {
    if (!reactive || player.board.hit(event) < 0) openLarge(card);
  });
  return card;
}

function build() {
  for (const card of cards.splice(0)) {
    onScreen.unobserve(card.node);
    card.player.free();
  }
  // In a group: what the app ships, then scene by scene, so the looks of one scene stand side by side.
  const place = (p) => (p.shipped ? -1 : DATA.scenes.findIndex((s) => s.id === p.scene));
  const presets = [...DATA.presets].sort((a, b) => place(a) - place(b));
  $('cards').replaceChildren(...KINDS.map(([id, name, does]) => {
    const made = presets.filter((p) => kindOf(p) === id).map(createCard);
    cards.push(...made);
    return el('section', {},
      el('div', { className: 'group-head' }, el('h2', { textContent: name }), el('p', { textContent: does })),
      el('div', { className: 'grid' }, ...made.map((c) => c.node)));
  }));
  for (const card of cards) onScreen.observe(card.node);
  filter();
  showVerdicts();
}

// Applied when a filter changes, not when a verdict does: a marked card stays under the pointer.
function filter() {
  const verdict = $('filter').value;
  for (const card of cards) {
    card.node.hidden = !((kind === 'all' || card.kind === kind)
      && (verdict === 'all' || verdictOf(card.preset.file) === verdict));
  }
  for (const section of $('cards').children) {
    section.hidden = !section.querySelector('.card:not([hidden])');
  }
  $('empty').hidden = cards.some((c) => !c.node.hidden);
}

// ---- The large view ----

/** The cards the view steps through: those the page shows, in its order. */
const shownCards = () => cards.filter((c) => !c.node.hidden);

function openLarge(card) {
  large?.player.free();
  large = { card, player: createPlayer(card.preset, true) };
  const list = shownCards();
  const at = list.indexOf(card);
  $('large-name').textContent = card.preset.name;
  $('large-place').textContent = `${at + 1} of ${list.length}`;
  $('large-description').textContent = card.preset.description ?? '';
  $('large-board').replaceChildren(large.player.board.canvas);
  $('large-layers').replaceChildren(layerList(card.preset, large.player));
  $('large-verdict').replaceChildren(verdictButtons(card.preset));
  $('previous').disabled = at <= 0;
  $('next').disabled = at >= list.length - 1;
  showVerdicts();
  if (!$('large').open) $('large').showModal();
  $('large-board').focus();
  if (paused) large.player.still();
}

function step(by) {
  const list = shownCards();
  const card = list[list.indexOf(large?.card) + by];
  if (large && card) openLarge(card);
}

function closeLarge() {
  const card = large?.card;
  large?.player.free();
  large = null;
  if ($('large').open) $('large').close();
  card?.node.focus(); // the one the view ended on, not the one it was opened from
}

function typed(event, isDown) {
  if (!large || event.repeat) return;
  // Tab and Esc stay the browser's (the way out of the board), PageUp and PageDown the view's.
  if (['Tab', 'Escape', 'PageUp', 'PageDown'].includes(event.code)) return;
  event.preventDefault();
  const code = event.code;
  const key = layout.keys.findIndex((k) => k.id === code || (code === 'Space' && k.id === 'Space.1'));
  large.player.hand(key, isDown);
}

// ---- The page by keyboard ----

/** The card next to `from` in the direction of an arrow key, or undefined at the edge. */
function beside(from, arrow) {
  const list = shownCards();
  const at = list.indexOf(from);
  if (arrow === 'ArrowLeft') return list[at - 1];
  if (arrow === 'ArrowRight') return list[at + 1];
  const { left, top } = from.node.getBoundingClientRect();
  const far = ({ box }) => Math.abs(box.top - top) * 10 + Math.abs(box.left - left); // the nearest row, then column
  return list.map((card) => ({ card, box: card.node.getBoundingClientRect() }))
    .filter(({ box }) => (arrow === 'ArrowUp' ? top - box.top : box.top - top) > 1)
    .sort((a, b) => far(a) - far(b))[0]?.card;
}

function shortcut(event) {
  if (large || event.ctrlKey || event.altKey || event.metaKey || event.target.closest('select, textarea')) return;
  const verdict = { k: 'keep', m: 'maybe', r: 'remove' }[event.key.toLowerCase()];
  const node = document.activeElement.closest('.card');
  const card = shownCards().find((c) => c.node === node);
  if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) {
    event.preventDefault();
    const top = document.querySelector('.bar').getBoundingClientRect().bottom;
    // The first arrow goes to the first card in view.
    const to = card ? beside(card, event.key) : shownCards().find((c) => c.node.getBoundingClientRect().top >= top);
    to?.node.focus();
  } else if (event.key === 'Enter' && card && document.activeElement === node) {
    openLarge(card);
  } else if (verdict && card && !event.repeat) {
    // A verdict goes on to the next card; the same one again takes it back and stays.
    const taken = verdictOf(card.preset.file) === verdict;
    setVerdict(card.preset.file, verdict);
    if (!taken) beside(card, 'ArrowRight')?.node.focus();
  }
}

// ---- Start ----

let before = performance.now();
function tick(now) {
  requestAnimationFrame(tick);
  if (now - before < FRAME_MS) return;
  // A tab that was away does not jump.
  const dt = Math.min(now - before, 50);
  before = now;
  if (large) {
    if (!paused || now < large.player.liveUntil) large.player.frame(dt);
  } else {
    for (const card of cards) {
      if (card.visible && !card.node.hidden && (!paused || now < card.player.liveUntil)) card.player.frame(dt);
    }
  }
}

function showPause() {
  $('pause').textContent = paused ? 'Play' : 'Pause';
}

async function start() {
  engine = await loadEngine(DATA.wasm);
  $('board').append(...DATA.boards.map((b) => el('option', { value: b.id, textContent: b.name })));
  $('board').onchange = () => {
    boardData = DATA.boards.find((b) => b.id === $('board').value);
    layout = JSON.parse(boardData.text);
    build();
  };
  $('board').value = boardData.id;
  $('filter').onchange = filter;
  for (const [id, name] of [['all', 'All'], ...KINDS]) {
    const count = DATA.presets.filter((p) => id === 'all' || kindOf(p) === id).length;
    const button = el('button', { type: 'button' }, name, el('small', { textContent: count }));
    button.dataset.kind = id;
    button.setAttribute('aria-pressed', String(id === kind));
    button.onclick = () => {
      kind = id;
      for (const b of $('tabs').children) b.setAttribute('aria-pressed', String(b === button));
      filter();
      scrollTo(0, 0);
    };
    $('tabs').append(button);
  }
  document.addEventListener('keydown', shortcut);
  // What is scrolled to stays clear of the sticky toolbar, however many lines it takes.
  new ResizeObserver(([bar]) => {
    document.documentElement.style.scrollPaddingTop = `${bar.borderBoxSize[0].blockSize + 8}px`;
  }).observe(document.querySelector('.bar'));
  $('pause').onclick = () => {
    paused = !paused;
    showPause();
    // Cards off screen get their still when they come into view.
    for (const card of cards) card.drawn = paused && card.visible;
  };
  $('copy').onclick = copyPicks;
  $('close').onclick = closeLarge;
  for (const [id, by] of [['previous', -1], ['next', 1]]) $(id).onclick = () => step(by);
  $('large').addEventListener('keydown', (event) => {
    const by = { PageUp: -1, PageDown: 1 }[event.code];
    if (!by) return;
    event.preventDefault();
    step(by);
  });
  // After a click the keys go to the board again: a space must not press the button once more.
  $('large').addEventListener('click', (event) => {
    if (event.detail && event.target.closest('button') && large) $('large-board').focus({ preventScroll: true });
  });
  $('large').addEventListener('close', () => {
    // `close` arrives later: a view opened since then stays.
    if (!$('large').open) closeLarge();
  });
  $('large-board').addEventListener('keydown', (e) => typed(e, true));
  $('large-board').addEventListener('keyup', (e) => typed(e, false));
  $('large-board').addEventListener('blur', () => large?.player.release());
  showPause();
  build();
  requestAnimationFrame(tick);
}

start().catch((e) => {
  $('cards').replaceChildren(el('p', { className: 'error', textContent: `The page could not start: ${e.message}` }));
  console.error(e);
});
