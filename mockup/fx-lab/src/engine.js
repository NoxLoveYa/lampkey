'use strict';
// The effects crate as WebAssembly (`ls_*` in crates/effects-wasm), after site/js/engine.js. A trap leaves
// an instance unusable: a fresh one takes its place and the previews of the old one are `stale`.

async function loadEngine(base64) {
  const module = await WebAssembly.compile(Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)));
  const spawn = () => ({ x: new WebAssembly.Instance(module, {}).exports, dead: false });
  let current = spawn();
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  const memory = (x) => new Uint8Array(x.memory.buffer); // a call may grow memory: take a fresh view

  function call(instance, fn) {
    try {
      return fn(instance.x);
    } catch (error) {
      if (error instanceof WebAssembly.RuntimeError && instance === current) {
        instance.dead = true;
        current = spawn();
      }
      throw error;
    }
  }

  return {
    /** `madeOn`: the layout text of the board whose keys the preset paints, when it paints some. */
    preview(presetText, layoutText, madeOn) {
      const instance = current;
      const handle = call(instance, (x) => {
        const texts = [presetText, layoutText, ...(madeOn ? [madeOn] : [])].map((text) => {
          const bytes = encoder.encode(text);
          const ptr = x.ls_alloc(bytes.length);
          memory(x).set(bytes, ptr);
          return [ptr, bytes.length];
        });
        const made = (madeOn ? x.ls_create_fitted : x.ls_create)(...texts.flat());
        const message = made ? '' : decoder.decode(memory(x).slice(x.ls_error_ptr(), x.ls_error_ptr() + x.ls_error_len()));
        for (const [ptr] of texts) x.ls_free(ptr);
        if (!made) throw new Error(message);
        return made;
      });
      const keys = call(instance, (x) => x.ls_key_count(handle));
      return {
        get stale() { return instance.dead; },
        needsInput: call(instance, (x) => x.ls_needs_input(handle)) === 1,
        press(index, down) {
          call(instance, (x) => x.ls_press(handle, index, down ? 1 : 0));
        },
        // `keys * 3` bytes of RGB, copied out of the module.
        render(ms) {
          return call(instance, (x) => {
            const ptr = x.ls_render(handle, ms);
            return memory(x).slice(ptr, ptr + keys * 3);
          });
        },
        free() {
          if (!instance.dead) call(instance, (x) => x.ls_destroy(handle));
        },
      };
    },
  };
}
