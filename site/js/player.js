// Drives one keyboard canvas: preview from the engine, draw loop, press easing, the visitor's own keys.
// Imports the engine only through the objects it is given (engine.preview / preview.render / preview.press).

import { createGLBoard } from './board-gl.js';
import { createBoard2D } from './board-2d.js';
import { createGhost, openAt, studyPreset, typedScript } from './showcase.js';
import { isSpaceSlot } from './space-bar.js';

export function reducedMotion() {
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

// Keys typed into a text field are not for the keyboard on the page; a radio button or a checkbox takes no text.
const NO_TEXT = /^(radio|checkbox|button|submit|reset|range|color)$/;
export const typing = (el) => !!el && (el.isContentEditable || /^(TEXTAREA|SELECT)$/.test(el.tagName) || (el.tagName === 'INPUT' && !NO_TEXT.test(el.type)));
// Space, Enter and the keys that move about belong to the control that has the focus.
const STEERS = /^(Space|Enter|NumpadEnter|Arrow\w+|Home|End|PageUp|PageDown)$/;
const operates = (e) => STEERS.test(e.code) && !!e.target.closest?.('button, a[href], input, summary');
/** A keydown that is not for a keyboard on the page: a repeat or shortcut, taken already, typed into a field or a list, or a control's own. */
export const elsewhere = (e) => e.repeat || e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented || typing(e.target) || operates(e) || !!e.target.closest?.('[role=listbox]');

const FPS = 40;
const QUIET = 5000; // ms without a key of the visitor's before the page presses keys again
const TYPED_QUIET = 8000; // the same where the page types (`types`)
const TYPED_LEAD = 350; // ms before it types: the board has arrived by then (CHANGE in scene/stage.js)
const LOST_GIVE_UP = 3000; // a lost WebGL context that does not come back in this long: draw flat instead

// makeGL(canvas, layout, options): the WebGL board to use, null when WebGL is refused.
// draw(board, rgb, pressed): draws a frame on it.
// onPress(key, down, byVisitor): after a press went to the engine.
// intercept(key): a key of the visitor's keyboard going down; true keeps it from the engine.
// The player starts asleep: it draws nothing, hears no key and holds no preview until `wake()`.
export function createPlayer({ engine, canvas, layout, layoutText, onFrame = null, onPress = null, intercept = null, makeGL = createGLBoard, draw = (on, rgb, pressed) => on.draw(rgb, pressed) }) {
  let board = null;
  let gl = true;
  let awake = false;
  let ghost = false; // a reactive preset has keys pressed for it while nobody types (showcase.js)
  let types = false; // it types a few keys now and then instead
  let fps = FPS;
  let preview = null;
  let presetText = '';
  let presetSource = null; // the layout file the preset was made on, to fit its painted keys
  let reactive = false;
  let t0 = performance.now();
  let tPaused = 0;
  let lastT = -1; // time of the last render of `preview`: the engine's clock only goes forward
  let playing = false;
  let raf = 0;
  let last = 0;
  let visible = true;
  let lastUserPress = -1e9;
  let study = null; // when the preset looks its best, and the presses it needs (with `ghost`)
  let script = null; // those presses, running
  let index = new Map();
  let bar = []; // the key indices of the slots under the space bar
  let pressed = new Float32Array(0);
  let target = new Uint8Array(0);
  let lostTimer = 0;
  let io;
  let ro;
  const keyed = new Set(); // codes this board got the keydown of: their keyup is its own, wherever the board is by then

  // A canvas that has given out a WebGL context never gives a 2D one: put a fresh element in its place.
  function freshCanvas() {
    const old = canvas;
    canvas = old.cloneNode(false);
    canvas.style.visibility = ''; // hidden by the board of a lost context
    old.replaceWith(canvas);
    if (io) {
      io.unobserve(old);
      ro.unobserve(old);
      io.observe(canvas);
      ro.observe(canvas);
    }
  }

  function makeBoard() {
    clearTimeout(lostTimer);
    if (board && board.destroy) board.destroy();
    board = null;
    if (gl) board = makeGL(canvas, layout, { onLost, onRestored });
    if (!board) {
      if (!canvas.getContext('2d')) freshCanvas();
      canvas.dataset.flat = ''; // the page may give a flat board another place
      board = createBoard2D(canvas, layout, { legends: true, margin: 8 });
    }
    board.resize();
  }

  function onLost() {
    clearTimeout(lostTimer);
    lostTimer = setTimeout(() => {
      gl = false;
      makeBoard();
      if (!playing) paintOnce();
    }, LOST_GIVE_UP);
  }

  function onRestored() {
    clearTimeout(lostTimer);
    if (!playing) paintOnce();
  }

  function makePreview() {
    if (preview) preview.free();
    preview = null;
    lastT = -1;
    if (!presetText || !awake) return;
    preview = fresh();
    reactive = preview.needsInput;
  }

  const fresh = () => engine.preview(presetText, layoutText, presetSource);

  // A new preview of the same preset: the engine cannot go back in time and the old one may belong to a
  // restarted engine. The keys held down stay held.
  function revive() {
    makePreview();
    if (preview) target.forEach((down, i) => { if (down && (i === bar[0] || !bar.includes(i))) preview.press(i, true); });
  }

  function build() {
    study = null;
    script = null;
    index = new Map(layout.keys.map((k, i) => [k.id, i]));
    // 60 / 80 % boards have the slots `Space.n` and no `Space`: the key (event.code `Space`) is the first
    // slot, and the engine lights the whole bar for a press on any of them.
    bar = layout.keys.flatMap((k, i) => (isSpaceSlot(k.id) ? [i] : []));
    if (bar.length && !index.has('Space')) index.set('Space', bar[0]);
    pressed = new Float32Array(layout.keys.length);
    target = new Uint8Array(layout.keys.length);
    makePreview();
  }

  function frameAt(tMs, dt) {
    if (!awake) return;
    if (presetText && (!preview || preview.stale || tMs < lastT)) revive();
    if (!preview) {
      draw(board, null, null);
      if (onFrame) onFrame(null, dt, tMs);
      return;
    }
    const rgb = preview.render(tMs);
    lastT = tMs;
    if (onFrame) onFrame(rgb, dt, tMs); // before the next engine call: `rgb` is a view into wasm memory
    for (let i = 0; i < pressed.length; i++) {
      const goal = target[i];
      const rate = goal ? dt / 60 : dt / 140;
      pressed[i] = goal ? Math.min(1, pressed[i] + rate) : Math.max(0, pressed[i] - rate);
    }
    draw(board, rgb, pressed);
  }

  function now() {
    return playing ? performance.now() - t0 : tPaused;
  }

  const active = () => awake && playing && visible && !document.hidden;

  // The loop only runs while the player is awake and plays, the canvas is on screen and the tab is shown.
  function schedule() {
    if (!active() || raf) return;
    last = 0;
    raf = requestAnimationFrame(loop);
  }

  function loop(ts) {
    raf = 0;
    if (!active()) return;
    raf = requestAnimationFrame(loop);
    const dt = ts - last;
    if (dt < 1000 / fps - 2) return;
    last = ts;
    const t = now();
    if (ghost && reactive && t - lastUserPress > (types ? TYPED_QUIET : QUIET)) {
      if (!script) {
        script = createGhost(types ? typedScript(layout) : learn().script, (i, down) => {
          if (down && target[i]) return false; // a key the visitor holds is theirs to let go of
          press(i, down);
          return true;
        });
        script.begin(t + (types ? TYPED_LEAD : 0));
      }
      script.run(t);
    }
    try {
      frameAt(t, Math.min(dt, 80));
    } catch {
      /* a failed frame keeps the last picture */
    }
  }

  const learn = () => (study ??= studyPreset(fresh, layout, presetText, presetSource));

  // Lets go of the keys the page pressed by itself.
  function endGhosts() {
    if (script) script.letGo();
    script = null;
  }

  function press(i, down, byVisitor = false) {
    if (byVisitor && down) endGhosts(); // or the release of a ghost on the same key would end the visitor's press
    if (i == null || i < 0 || i >= target.length || !!target[i] === down) return;
    // The caps of the space bar sink together.
    const caps = bar.includes(i) ? bar : [i];
    if (!preview) {
      // or the next preview would get the key back held
      if (!down) for (const s of caps) target[s] = 0;
      return;
    }
    try {
      if (preview.stale) revive();
      for (const s of caps) target[s] = down ? 1 : 0;
      preview.press(i, down);
      if (onPress) onPress(i, down, byVisitor);
    } catch {
      /* a lost press: the next frame makes a new preview if the engine restarted */
    }
    if (!playing) paintOnce();
  }

  window.addEventListener('keydown', (e) => {
    if (elsewhere(e) || !visible || !awake) return;
    const i = index.get(e.code);
    if (i === undefined) return;
    lastUserPress = now();
    if (intercept && intercept(i)) return;
    keyed.add(e.code);
    press(i, true, true);
  });
  // a key that went down here comes up here: no filter, or it stays held
  window.addEventListener('keyup', (e) => {
    if (!keyed.delete(e.code)) return;
    lastUserPress = now();
    press(index.get(e.code), false, true);
  });
  // The keyup of a held key never arrives once the window loses focus.
  const letGo = () => {
    keyed.clear();
    endGhosts();
    target.forEach((down, i) => { if (down) press(i, false); });
  };
  window.addEventListener('blur', letGo);
  document.addEventListener('visibilitychange', schedule);

  io = new IntersectionObserver((es) => {
    visible = es[es.length - 1].isIntersecting;
    schedule();
  }, { threshold: 0.05 });
  io.observe(canvas);
  ro = new ResizeObserver(() => {
    if (!board) return;
    board.resize();
    paintOnce(); // a canvas of a new size is empty
  });
  ro.observe(canvas);

  function paintOnce() {
    try { frameAt(now(), 16); } catch { /* ignore */ }
  }

  const api = {
    get board() { return board; },
    get playing() { return playing; },
    get reactive() { return reactive; },
    // The preset text, or '' for an empty board; `source` is the layout file the preset was made on, or null.
    setPreset(text, startAt = 0, source = null) {
      const old = presetText;
      const oldSource = presetSource;
      presetText = text;
      presetSource = source;
      try {
        build();
      } catch (e) {
        presetText = old;
        presetSource = oldSource;
        try { build(); } catch { /* old preset no longer builds: leave empty */ }
        throw e;
      }
      if (!presetText) reactive = false;
      t0 = performance.now() - startAt;
      tPaused = startAt;
      lastUserPress = -1e9;
      if (!playing) paintOnce();
    },
    /** A press by pointer or by a script; `i` is a key index. */
    press(i, down) {
      lastUserPress = now();
      press(i, down, true);
    },
    get canvas() { return canvas; },
    /** Lets go of every key that is down, the visitor's and the page's own. */
    letGo,
    /** Plays a reactive preset by itself while nobody types. */
    set ghost(v) {
      if (!v) endGhosts();
      ghost = v;
    },
    /** With `ghost`: types a few keys now and then, instead of the presses that show most of the preset. */
    set types(v) { types = v; },
    /** Frames per second at most; 0: the usual number. */
    set fps(v) { fps = v || FPS; },
    /** Draws and hears keys from now on; the next `setPreset` makes the preview. */
    wake() {
      awake = true;
      // On the screen until the observer says otherwise: it says so a frame late, and a key pressed meanwhile would be lost.
      // Observed anew, it says where the canvas is even when that has not changed.
      visible = true;
      io.unobserve(canvas);
      io.observe(canvas);
      schedule();
    },
    /** Lets go of the keys, gives the preview back and stops. */
    sleep() {
      letGo();
      awake = false;
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      if (preview) preview.free();
      preview = null;
    },
    /** Looks at a preset ahead of time, so that its first frame comes at once: the study of a reactive one takes a while. */
    study(text) { studyPreset(() => engine.preview(text, layoutText, null), layout, text); },
    /** The engine time on the board, ms: what `setPreset` takes to swap a preset without a jump. */
    get time() { return now(); },
    /** Draws a still board again, for a change that is not the preset's (its camera). */
    repaint() { if (!playing) paintOnce(); },
    setLayout(l, text) {
      layout = l;
      layoutText = text;
      board.setLayout(l);
      build();
      board.resize();
      if (!playing) paintOnce();
    },
    // a single still frame at tMs, drawn now, from a new preview: ripples of earlier presses are not in it
    showAt(tMs) {
      tPaused = tMs;
      if (presetText) revive();
      paintOnce();
    },
    /** The still picture that shows what the preset does: lit, with the presses a reactive one needs. */
    showStill() {
      if (!presetText || !awake) { paintOnce(); return; }
      if (preview) preview.free();
      preview = openAt(fresh, learn());
      reactive = preview.needsInput;
      tPaused = study.at;
      lastUserPress = -1e9; // it was on the clock of before
      lastT = -1;
      paintOnce();
    },
    play() {
      if (playing) return;
      t0 = performance.now() - tPaused;
      playing = true;
      schedule();
    },
    pause() {
      if (!playing) return;
      // the loop that would let go of a key the page pressed by itself stops here: release it now, or the still frame shows it down
      endGhosts();
      tPaused = performance.now() - t0;
      playing = false;
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
    },
  };

  makeBoard();
  return api;
}
