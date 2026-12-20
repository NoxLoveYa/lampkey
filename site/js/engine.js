// The led-setter effects engine (Rust compiled to WebAssembly by `cargo xtask site`) for the site.
// ES module, no dependencies; runs in browsers and in Node 22.
//
//   const engine = await loadEngine();                       // site/gen/effects.wasm next to the page
//   const error = engine.validate(presetText);               // string, or null when the preset is valid
//   const preview = engine.preview(presetText, layoutText); // throws Error(message) when invalid
//   preview.keyCount;                                        // keys of the layout
//   preview.needsInput;                                      // true when the preset reacts to key presses
//   preview.press(keyIndex, true);                           // press / release (a reactive preset ripples)
//   const rgb = preview.render(performance.now());           // Uint8Array, keyCount * 3 bytes, layout key order
//   preview.free();                                          // when the preview is no longer shown
//
// `render` returns a view into wasm memory: copy it if you keep it past the next engine call.

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * @param {URL | string} wasmUrl The module. In Node a file URL or a plain path also works.
 * @returns {Promise<Engine>}
 */
export async function loadEngine(wasmUrl = new URL('../gen/effects.wasm', import.meta.url)) {
  const x = (await instantiate(wasmUrl)).exports;
  const memory = () => new Uint8Array(x.memory.buffer); // a call may grow memory: take a fresh view each time

  const lastError = () => decoder.decode(memory().subarray(x.ls_error_ptr(), x.ls_error_ptr() + x.ls_error_len()));

  /** Copies `text` into the module; returns the buffer address and the byte length. */
  const put = (text) => {
    const bytes = encoder.encode(text);
    const ptr = x.ls_alloc(bytes.length);
    memory().set(bytes, ptr);
    return { ptr, len: bytes.length };
  };

  /** Runs `fn` with the module's copy of each text, and frees the copies. */
  const withTexts = (texts, fn) => {
    const bufs = texts.map(put);
    try {
      return fn(...bufs.flatMap((b) => [b.ptr, b.len]));
    } finally {
      bufs.forEach((b) => x.ls_free(b.ptr));
    }
  };

  return {
    validate: (presetText) => (withTexts([String(presetText)], x.ls_validate) === 0 ? null : lastError()),

    preview(presetText, layoutText) {
      const handle = withTexts([String(presetText), String(layoutText)], x.ls_create);
      if (handle === 0) throw new Error(lastError());
      return new Preview(x, memory, handle);
    },
  };
}

class Preview {
  #x;
  #memory;
  #handle;

  constructor(x, memory, handle) {
    this.#x = x;
    this.#memory = memory;
    this.#handle = handle;
    this.keyCount = x.ls_key_count(handle);
    this.needsInput = x.ls_needs_input(handle) === 1;
  }

  /** @param {number} tMs Any clock in milliseconds that only goes forward, such as `performance.now()`. */
  render(tMs) {
    this.#alive();
    const ptr = this.#x.ls_render(this.#handle, tMs);
    return this.#memory().subarray(ptr, ptr + this.keyCount * 3);
  }

  /** @param {number} keyIndex Index in the layout's `keys`. */
  press(keyIndex, down) {
    this.#alive();
    this.#x.ls_press(this.#handle, keyIndex, down ? 1 : 0);
  }

  free() {
    if (this.#handle === 0) return;
    this.#x.ls_destroy(this.#handle);
    this.#handle = 0;
  }

  #alive() {
    if (this.#handle === 0) throw new Error('preview was freed');
  }
}

async function instantiate(source) {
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
    return (await WebAssembly.instantiate(bytes, {})).instance;
  }
  const response = await fetch(url);
  if (!response.ok) throw new Error(`could not load ${url}: ${response.status} ${response.statusText}`);
  // `instantiateStreaming` wants `application/wasm`, which some static hosts do not send.
  const bytes = await response.arrayBuffer();
  return (await WebAssembly.instantiate(bytes, {})).instance;
}

/** @typedef {{ validate(presetText: string): string | null, preview(presetText: string, layoutText: string): Preview }} Engine */
