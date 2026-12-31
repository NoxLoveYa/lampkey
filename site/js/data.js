// Loads the engine, the layout files and the preset files. Every URL is relative to the page.
// The index and the preset files come from community pull requests: every field is untrusted, so
// the index is cleaned here and nothing else reads a raw entry.

import { loadEngine } from './engine.js';

export const DEFAULT_LAYOUT = 'generic/ansi-full';

// Limits from docs/PRESETS.md sections 2 and 3.
const INDEX_LIMIT = 1024 * 1024;
const PRESET_LIMIT = 64 * 1024;

export const PRESET_ID = /^(profile|effect)\/[a-z0-9-]{1,48}$/;
export const HEX_COLOR = /^#[0-9a-f]{6}$/i;
const LAYOUT_ID = /^[a-z0-9-]{1,32}\/[a-z0-9-]{1,48}$/;

/** The body of `url` as text; refuses a body over `limit` bytes before it is read in full. */
async function getText(url, limit = Infinity) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  if (Number(r.headers.get('content-length')) > limit) throw new Error(`${url}: over ${limit} bytes`);
  if (!r.body) {
    const text = await r.text();
    if (new Blob([text]).size > limit) throw new Error(`${url}: over ${limit} bytes`);
    return text;
  }
  const reader = r.body.getReader();
  const chunks = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit) {
      reader.cancel().catch(() => {});
      throw new Error(`${url}: over ${limit} bytes`);
    }
    chunks.push(value);
  }
  return new Blob(chunks).text();
}

export const engineReady = () => loadEngine();

const text = (v) => (typeof v === 'string' ? v : '');
const MADE = ['base', 'animated', 'reactive', 'painted'];

/** One index entry with every field in its expected type, or null when it cannot be listed. */
function cleanEntry(e) {
  if (!e || typeof e !== 'object' || typeof e.id !== 'string' || !PRESET_ID.test(e.id)) return null;
  const kind = e.id.split('/')[0];
  if (typeof e.name !== 'string' || !e.name.trim() || e.kind !== kind) return null;
  return {
    id: e.id,
    kind,
    name: e.name,
    author: text(e.author),
    description: text(e.description),
    tags: Array.isArray(e.tags) ? e.tags.filter((t) => typeof t === 'string' && t) : [],
    layout: typeof e.layout === 'string' && LAYOUT_ID.test(e.layout) ? e.layout : '', // the board the preset was made on
    // from the site's build (xtask/src/site_data.rs); the samples have neither
    made: MADE.includes(e.made) ? e.made : 'base', // the group of the grid: what lies over its base
    layers: (Array.isArray(e.layers) ? e.layers : []).map((l) => ({ effect: text(l?.effect), role: text(l?.role) })), // the top one first
  };
}

/** The entry `id` names. An effect preset that gained a base layer is a profile now: its old id still finds it. */
export const findPreset = (presets, id) => presets.find((p) => p.id === id)
  ?? presets.find((p) => p.id === id.replace(/^effect\//, 'profile/'));

// A Preset index: the built one (gen/presets), else the samples shipped with the site.
export async function loadPresetIndex() {
  for (const base of ['gen/presets', 'samples']) {
    try {
      const idx = JSON.parse(await getText(`${base}/index.json`, INDEX_LIMIT));
      const presets = (Array.isArray(idx.presets) ? idx.presets : []).map(cleanEntry).filter(Boolean);
      if (presets.length) return { base, presets };
    } catch {
      /* try the next base */
    }
  }
  throw new Error('No preset index found.');
}

const presetCache = new Map();
/** The text of a preset file, fetched once per page; a failed fetch is tried again next time. */
export function presetText(base, id) {
  if (!PRESET_ID.test(id)) return Promise.reject(new Error(`not a preset id: ${id}`));
  const url = `${base}/${id}.json`;
  if (!presetCache.has(url)) {
    presetCache.set(url, getText(url, PRESET_LIMIT).catch((e) => {
      presetCache.delete(url);
      throw e;
    }));
  }
  return presetCache.get(url);
}

const ROLE = /^(base|animated|reactive)$/;
/**
 * gen/effects.json, made by `cargo xtask site`: `effects`, those of the app beside the basics, in its order, each with its
 * own `settings`; `basics`, the settings of the basics by type.
 */
export async function loadEffects() {
  const { effects, basics } = JSON.parse(await getText('gen/effects.json', INDEX_LIMIT));
  return { effects: effects.filter((e) => ROLE.test(e.role)), basics };
}

export async function loadLayoutList() {
  const idx = JSON.parse(await getText('gen/layouts/index.json'));
  return idx.layouts;
}

/**
 * gen/brands.json, made by `cargo xtask site` from the app's registry of brands: each `{ id, name }`, `id` the folder of
 * its layout ids, in the registry's order; [] when it cannot be read.
 */
export async function loadBrands() {
  try {
    const { brands } = JSON.parse(await getText('gen/brands.json', INDEX_LIMIT));
    return (Array.isArray(brands) ? brands : []).filter((b) => text(b?.id) && text(b?.name));
  } catch {
    return [];
  }
}

/**
 * The layout list as picker groups: the generic boards first, then one group per brand (the folder of the id), named as
 * `brands` ([`loadBrands`]) does, else by the first word of the first layout's name. Each group: { key, title, layouts }.
 */
export function groupLayouts(list, brands) {
  const groups = new Map();
  for (const l of list) {
    const key = l.id.split('/')[0];
    const title = () => brands.find((b) => b.id === key)?.name ?? (l.name || key).split(' ')[0];
    if (!groups.has(key)) groups.set(key, { key, title: key === 'generic' ? 'Generic boards' : title(), layouts: [] });
    groups.get(key).layouts.push(l);
  }
  return [...groups.values()];
}

const layoutCache = new Map();
export function loadLayout(id) {
  if (!LAYOUT_ID.test(id)) return Promise.reject(new Error(`not a layout id: ${id}`));
  if (!layoutCache.has(id)) {
    layoutCache.set(
      id,
      getText(`gen/layouts/${id}.json`)
        .then((body) => ({ text: body, layout: JSON.parse(body) }))
        .catch((e) => {
          layoutCache.delete(id);
          throw e;
        }),
    );
  }
  return layoutCache.get(id);
}
