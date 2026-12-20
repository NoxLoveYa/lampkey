// Loads the engine, the layout files and the preset files. Every URL is relative to the page.

import { loadEngine } from './engine.js';

export const DEFAULT_LAYOUT = 'wooting/two-he-iso';

async function getText(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r.text();
}

export const engineReady = () => loadEngine();

// A Preset index: the built one (gen/presets), else the samples shipped with the site.
export async function loadPresetIndex() {
  for (const base of ['gen/presets', 'samples']) {
    try {
      const idx = JSON.parse(await getText(`${base}/index.json`));
      if (Array.isArray(idx.presets) && idx.presets.length) return { base, presets: idx.presets };
    } catch {
      /* try the next base */
    }
  }
  throw new Error('No preset index found.');
}

export const presetText = (base, id) => getText(`${base}/${id}.json`);

export async function loadLayoutList() {
  const idx = JSON.parse(await getText('gen/layouts/index.json'));
  return idx.layouts;
}

const layoutCache = new Map();
export function loadLayout(id) {
  if (!layoutCache.has(id)) {
    layoutCache.set(
      id,
      getText(`gen/layouts/${id}.json`).then((text) => ({ text, layout: JSON.parse(text) })),
    );
  }
  return layoutCache.get(id);
}
