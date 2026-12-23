// Runs in each page before its scripts: what the pages' engine does, counted at the wasm exports.
export const INSTRUMENT = `(() => {
  const s = window.__site = { create: 0, destroy: 0, press: 0, render: 0, backwards: 0, lastLit: -1, lastPicture: 0, held: 0, heldKeys: [] };
  const lastT = new Map();
  const held = new Map();
  s.heldOn = () => []; // the keys held on the previews with that many keys: tells the boards of the grid from the opening's
  s.boards = () => 0; // the previews with that many keys
  // one preview's own keys: many boards press the same key by themselves
  s.down = 0; // the preview a key went down on last
  const downs = new Map(); // preview -> keys that went down on it
  s.downs = (h) => downs.get(h) ?? 0;
  s.holds = (h, i) => !!held.get(h)?.has(i);
  // the hero's preview is the one with a layer named 'Your keys'; lastLit alone may be of any board on the page
  const heroes = new Set();
  s.heroLit = -1;
  const texts = new Map(); // preview -> its preset file
  const lits = new Map(); // preview -> keys lit in its last picture
  // lit keys of every preview whose file holds "needle": tells one board from another
  const pictures = new Map(); // preview -> a hash of its last picture
  const holding = (needle) => [...held.keys()].filter((h) => texts.get(h).includes(needle));
  s.litOf = (needle) => holding(needle).map((h) => lits.get(h) ?? 0);
  s.pictureOf = (needle) => holding(needle).map((h) => pictures.get(h));
  s.textOf = (needle) => holding(needle).map((h) => texts.get(h));
  // every WebGL context the page makes: a page may hold at most 4 live ones
  const gl = new Set();
  const getContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
    const c = getContext.call(this, type, ...rest);
    if (c && /webgl/.test(type)) gl.add(c);
    return c;
  };
  s.contexts = () => [...gl].filter((c) => !c.isContextLost()).length;
  // every picture of the ground: its own data-frames is written only every 30th
  s.ground = 0;
  const drawArrays = WebGL2RenderingContext.prototype.drawArrays;
  WebGL2RenderingContext.prototype.drawArrays = function (...a) {
    if (this.canvas.id === 'ground-canvas') s.ground++;
    return drawArrays.apply(this, a);
  };
  const inst = WebAssembly.instantiate;
  WebAssembly.instantiate = async function (...a) {
    const r = await inst.apply(this, a);
    const x = r.instance.exports;
    const w = { ...x };
    s.heldOn = (count) => [...held].flatMap(([h, k]) => (x.ls_key_count(h) === count ? [...k] : []));
    s.boards = (count) => [...held.keys()].filter((h) => x.ls_key_count(h) === count).length;
    const created = (make) => (...v) => { const h = make(...v); if (h) { s.create++; lastT.delete(h); downs.delete(h); held.set(h, new Set()); const text = new TextDecoder().decode(new Uint8Array(x.memory.buffer, v[0], v[1])); texts.set(h, text); lits.delete(h); if (text.includes('"Your keys"')) heroes.add(h); else heroes.delete(h); } return h; };
    w.ls_create = created(x.ls_create);
    w.ls_create_fitted = created(x.ls_create_fitted);
    w.ls_destroy = (h) => { s.destroy++; lastT.delete(h); held.delete(h); s.held = [...held.values()].reduce((n, k) => n + k.size, 0); return x.ls_destroy(h); };
    w.ls_press = (h, i, d) => { s.press++; if (d) { s.down = h; downs.set(h, s.downs(h) + 1); } const k = held.get(h); if (k) { if (d) k.add(i); else k.delete(i); } s.held = [...held.values()].reduce((n, k2) => n + k2.size, 0); s.heldKeys = [...held.values()].flatMap((k2) => [...k2]); return x.ls_press(h, i, d); };
    w.ls_render = (h, t) => {
      s.render++;
      if (t < (lastT.get(h) ?? -Infinity)) s.backwards++;
      lastT.set(h, t);
      s.lastT = t;
      const p = x.ls_render(h, t);
      const rgb = new Uint8Array(x.memory.buffer, p, x.ls_key_count(h) * 3);
      let lit = 0;
      s.lastPicture = rgb.reduce((n, v) => (n * 31 + v) % 4294967291, 7);
      pictures.set(h, s.lastPicture);
      for (let i = 0; i < rgb.length; i += 3) if (rgb[i] + rgb[i + 1] + rgb[i + 2] > 6) lit++;
      s.lastLit = lit;
      lits.set(h, lit);
      if (heroes.has(h)) s.heroLit = lit;
      return p;
    };
    return { module: r.module, instance: { exports: w } };
  };
})();`;
