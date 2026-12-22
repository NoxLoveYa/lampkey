'use strict';
// The page: cards grouped by scene, the stacks after them, the large view, verdicts.

const DATA = JSON.parse(document.getElementById('data').textContent);
const STORE = 'led-setter-fx-lab';
const VERDICTS = [['keep', 'Keep'], ['maybe', 'Maybe'], ['remove', 'Remove']];
/** After a press by hand a card stops typing by itself this long, and a paused card runs this long. */
const HAND_MS = 4000;
/** 30 frames a second at most, less a little for a screen whose refresh is not a multiple of it. */
const FRAME_MS = 1000 / 30 - 0.5;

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
  const count = (v) => DATA.presets.filter((p) => verdictOf(p.file) === v).length;
  $('counter').textContent = [...VERDICTS, ['undecided', 'Undecided']].map(([v, label]) => `${label} ${count(v)}`).join(' · ');
}

// A scene is kept or removed as a whole when every one of its own presets is; stacks do not count.
const wholeScenes = (verdict) => DATA.scenes.filter((scene) => {
  const own = cards.filter((c) => !c.stack && c.preset.scene === scene.id);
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
  let preview = null;
  let ms = 0; // the preview's own clock: it only runs while the player does
  let handUntil = 0;
  let error = null;

  function press(key, isDown) {
    if (isDown === down.has(key)) return;
    preview.press(key, isDown);
    isDown ? down.add(key) : down.delete(key);
  }

  // Never lets a broken scene take the page down: it says so on the card.
  function guard(fn) {
    if (error) return;
    try {
      if (!preview || preview.stale) {
        preview = engine.preview(preset.text, boardData.text);
        down.clear();
        ms = 0;
        preview.render(0);
      }
      fn();
    } catch (e) {
      error = e;
      board.canvas.after(el('p', { className: 'error', textContent: `This scene failed: ${e.message}` }));
    }
  }

  const player = {
    board,
    /** When a press by hand last asked a paused player to run. */
    liveUntil: 0,
    frame(dt) {
      guard(() => {
        ms += dt;
        if (preview.needsInput && !paused && ms >= handUntil) {
          for (const e of typist(ms)) press(e.key, e.down);
        }
        board.draw(preview.render(ms), down);
      });
    },
    /** A telling moment, for a player that does not move. */
    still() {
      player.free();
      guard(() => {
        const keys = ['KeyS', 'KeyK'].map((id) => layout.keys.findIndex((k) => k.id === id));
        const end = preview.needsInput ? 700 : 3000;
        let rgb;
        while (ms < end) {
          ms += 30;
          if (preview.needsInput && (ms === 420 || ms === 510)) preview.press(keys[ms === 420 ? 0 : 1], true);
          rgb = preview.render(ms);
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
      preview?.free();
      preview = null;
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

/** What the card says about a preset: its scene, or its layers from the top down, and whether it reads keys. */
function about(preset) {
  const file = JSON.parse(preset.text);
  const scenes = file.layers.map(({ effect }) => DATA.scenes.find((s) => s.id === effect.scene));
  const names = file.layers.map(({ effect }, i) => scenes[i]?.label
    ?? (effect.type === 'static' ? 'a colour' : `a ${effect.type}`));
  return {
    stack: file.kind === 'profile',
    reactive: scenes.some((s) => s?.reactive),
    title: names.join(' over '),
  };
}

function createCard(preset) {
  const { stack, reactive, title } = about(preset);
  const player = createPlayer(preset, false);
  const open = el('button', { type: 'button', textContent: preset.name, onclick: () => openLarge(card) });
  open.title = 'Open large';
  const node = el('article', { className: 'card' },
    player.board.canvas,
    el('h3', {}, open),
    el('p', { className: 'meta' }, `${title}. ${preset.description ?? ''}`),
    verdictButtons(preset));
  node.dataset.file = preset.file;
  const card = { preset, stack, reactive, title, node, player, visible: false, drawn: false };
  // Off a key the board opens large; on a key it presses (reactive) or opens (ambient).
  player.board.canvas.addEventListener('click', (event) => {
    if (!reactive || player.board.hit(event) < 0) openLarge(card);
  });
  return card;
}

/** A button that gives every preset of one scene the same verdict. */
function all(label, verdict, scene, made) {
  const button = el('button', {
    type: 'button',
    textContent: `${label} all`,
    onclick: () => {
      for (const card of made) verdicts[card.preset.file] = verdict;
      saveVerdicts();
    },
  });
  button.dataset.all = verdict;
  button.setAttribute('aria-label', `${label} all ${scene}`);
  return button;
}

function section(heading, made, ...buttons) {
  cards.push(...made);
  return el('section', {},
    el('div', { className: 'group-head' }, heading, ...buttons),
    el('div', { className: 'grid' }, ...made.map((c) => c.node)));
}

function build() {
  for (const card of cards.splice(0)) {
    onScreen.unobserve(card.node);
    card.player.free();
  }
  const stacks = DATA.presets.filter((p) => about(p).stack);
  const sections = DATA.scenes.flatMap((scene) => {
    const own = DATA.presets.filter((p) => p.scene === scene.id && !stacks.includes(p));
    if (!own.length) return [];
    const made = own.map(createCard);
    const heading = el('h2', {}, scene.label, el('small', { textContent: scene.reactive ? 'reactive' : 'ambient' }));
    return [section(heading, made, all('Keep', 'keep', scene.label, made), all('Remove', 'remove', scene.label, made))];
  });
  if (stacks.length) sections.push(section(el('h2', {}, 'Stacks'), stacks.map(createCard)));
  $('cards').replaceChildren(...sections);
  for (const card of cards) onScreen.observe(card.node);
  filter();
  showVerdicts();
}

// Applied when a filter changes, not when a verdict does: a marked card stays under the pointer.
function filter() {
  const verdict = $('filter').value;
  for (const card of cards) {
    const ofKind = kind === 'all'
      || (kind === 'stacks' ? card.stack : !card.stack && (kind === 'reactive') === card.reactive);
    card.node.hidden = !(ofKind && (verdict === 'all' || verdictOf(card.preset.file) === verdict));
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
  $('large-description').textContent = `${card.title}. ${card.preset.description ?? ''}`;
  $('large-board').replaceChildren(large.player.board.canvas);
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
  large?.player.free();
  large = null;
  if ($('large').open) $('large').close();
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
  for (const button of $('tabs').children) {
    button.onclick = () => {
      kind = button.dataset.kind;
      for (const b of $('tabs').children) b.setAttribute('aria-pressed', String(b === button));
      filter();
    };
  }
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
    if (event.detail && event.target.closest('button') && large) $('large-board').focus();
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
