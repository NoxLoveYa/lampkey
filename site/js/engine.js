// The led-setter effects engine (Rust compiled to WebAssembly by `cargo xtask site`) for the site.
// ES module, no dependencies; runs in browsers and in Node 22.
//
//   const engine = await loadEngine();                       // site/gen/effects.wasm next to the page
//   const error = engine.validate(presetText);               // string, or null when the preset is valid
//   const preview = engine.preview(presetText, layoutText[, sourceLayoutText]); // throws Error(message) when invalid
//                                                            // with the layout file the preset was made on, its painted keys
//                                                            // are fitted to layoutText as the app's key mapping does
//   preview.keyCount;                                        // keys of the layout
//   preview.needsInput;                                      // true when the preset reacts to key presses
//   preview.press(keyIndex, true);                           // press / release (a reactive preset ripples)
//   const rgb = preview.render(performance.now());           // Uint8Array, keyCount * 3 bytes, layout key order
//   preview.free();                                          // when the preview is no longer shown
//
// `render` returns a view into wasm memory: copy it if you keep it past the next engine call.
// The clock of one preview must only go forward: to show an earlier time, make a new preview.
//
// A trap inside the module (a Rust panic) leaves its state unusable. The engine then starts a fresh
// instance from the compiled module; the previews of the old instance are `stale` and throw on
// every call, and the caller makes new ones. `engine.restart()` does the same on demand.

const encoder = new TextEncoder();
const decoder = new TextDecoder();
const STALE = 'preview is stale: the engine restarted';

/**
 * @param {URL | string} wasmUrl The module. In Node a file URL or a plain path also works.
 * @returns {Promise<Engine>}
 */
export async function loadEngine(wasmUrl = new URL('../gen/effects.wasm', import.meta.url)) {
  const { module, instance } = await compile(wasmUrl);
  let current = spawn(instance);

  /** Runs `fn` on the instance `inst`; a trap retires the instance and starts a fresh one. */
  const run = (inst, fn) => {
    if (inst.dead) throw new Error(STALE);
    try {
      return fn(inst.x);
    } catch (e) {
      if (e instanceof WebAssembly.RuntimeError && inst === current) restart();
      throw e;
    }
  };

  function restart() {
    current.dead = true;
    current = spawn(new WebAssembly.Instance(module, {}));
  }

  const lastError = (x) => decoder.decode(memory(x).subarray(x.ls_error_ptr(), x.ls_error_ptr() + x.ls_error_len()));

  /** Runs `fn` with the module's copy of each text, and frees the copies. */
  const withTexts = (x, texts, fn) => {
    const ptrs = [];
    try {
      const args = texts.flatMap((text) => {
        const bytes = encoder.encode(text);
        const ptr = x.ls_alloc(bytes.length);
        ptrs.push(ptr);
        memory(x).set(bytes, ptr);
        return [ptr, bytes.length];
      });
      return fn(...args);
    } finally {
      for (const ptr of ptrs) {
        try {
          x.ls_free(ptr);
        } catch {
          /* the module trapped: it is replaced anyway */
        }
      }
    }
  };

  return {
    validate: (presetText) => run(current, (x) => (withTexts(x, [String(presetText)], x.ls_validate) === 0 ? null : lastError(x))),

    preview(presetText, layoutText, sourceLayoutText) {
      const inst = current;
      const handle = run(inst, (x) => {
        const fitted = sourceLayoutText != null;
        const texts = [String(presetText), String(layoutText), ...(fitted ? [String(sourceLayoutText)] : [])];
        const h = withTexts(x, texts, fitted ? x.ls_create_fitted : x.ls_create);
        if (h === 0) throw new Error(lastError(x));
        return h;
      });
      return new Preview(inst, run, handle);
    },

    restart,
  };
}

const spawn = (instance) => ({ x: instance.exports, dead: false });
const memory = (x) => new Uint8Array(x.memory.buffer); // a call may grow memory: take a fresh view each time

class Preview {
  #inst;
  #run;
  #handle;

  constructor(inst, run, handle) {
    this.#inst = inst;
    this.#run = run;
    this.#handle = handle;
    this.keyCount = run(inst, (x) => x.ls_key_count(handle));
    this.needsInput = run(inst, (x) => x.ls_needs_input(handle)) === 1;
  }

  /** True when the engine restarted after this preview was made: it can no longer be used. */
  get stale() {
    return this.#inst.dead;
  }

  /** @param {number} tMs Any clock in milliseconds that only goes forward, such as `performance.now()`. */
  render(tMs) {
    return this.#call((x, h) => {
      const ptr = x.ls_render(h, tMs);
      return memory(x).subarray(ptr, ptr + this.keyCount * 3);
    });
  }

  /** @param {number} keyIndex Index in the layout's `keys`. */
  press(keyIndex, down) {
    this.#call((x, h) => x.ls_press(h, keyIndex, down ? 1 : 0));
  }

  free() {
    const handle = this.#handle;
    if (handle === 0) return;
    this.#handle = 0;
    if (!this.#inst.dead) this.#run(this.#inst, (x) => x.ls_destroy(handle));
  }

  #call(fn) {
    if (this.#handle === 0) throw new Error('preview was freed');
    const handle = this.#handle;
    return this.#run(this.#inst, (x) => fn(x, handle));
  }
}

/** Fetches and compiles the module; returns it with a first instance. */
async function compile(source) {
  const isNode = typeof process !== 'undefined' && !!process.versions?.node;
  let url = source;
  if (typeof source === 'string') {
    // A scheme of two or more letters is a URL; `C:\x` and `/x` are Node paths.
    if (/^[a-z][a-z0-9+.-]+:/i.test(source)) url = new URL(source);
    else if (isNode) url = (await import('node:url')).pathToFileURL((await import('node:path')).resolve(source));
    else url = new URL(source, document.baseURI);
  }
  if (isNode && url.protocol === 'file:') {
    const bytes = await (await import('node:fs/promises')).readFile(url);
    return WebAssembly.instantiate(bytes, {});
  }
  const response = await fetch(url);
  if (!response.ok) throw new Error(`could not load ${url}: ${response.status} ${response.statusText}`);
  // `instantiateStreaming` wants `application/wasm`, which some static hosts do not send.
  const bytes = await response.arrayBuffer();
  return WebAssembly.instantiate(bytes, {});
}

/** @typedef {{ validate(presetText: string): string | null, preview(presetText: string, layoutText: string, sourceLayoutText?: string): Preview, restart(): void }} Engine */
