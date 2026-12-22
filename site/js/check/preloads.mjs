// Each page preloads what its script imports and the engine, so that the browser asks for all of it at once; presets.html also
// what the script imports later for that page. The lists are written by hand in site/template.html; this keeps them true.

import fs from 'node:fs';
import path from 'node:path';
import { PAGES, check, siteDir } from './harness.mjs';

const IMPORT = /^\s*(?:import|export)\s(?:[^'"]*?\sfrom\s)?['"](\.{1,2}\/[^'"]+)['"]/gm;

/** Every file `entry` imports, itself included, as paths under the site. */
export function imports(entry) {
  const found = new Set([entry]);
  for (const file of found) {
    for (const [, spec] of fs.readFileSync(path.join(siteDir, file), 'utf8').matchAll(IMPORT)) found.add(path.posix.join(path.posix.dirname(file), spec));
  }
  return [...found].sort();
}

export function preloadChecks() {
  for (const { id, file: page } of PAGES) {
    const html = fs.readFileSync(path.join(siteDir, page), 'utf8');
    const entry = /<script type="module" src="([^"]+)"/.exec(html)[1];
    const want = [...new Set([...imports(entry), ...(id === 'presets' ? imports('js/pages/presets.js') : [])])].sort();
    const have = [...html.matchAll(/<link rel="modulepreload" href="([^"]+)"/g)].map((m) => m[1]).sort();
    check(`${page}: the modulepreload list is what its script imports`, JSON.stringify(have) === JSON.stringify(want), `missing: ${want.filter((f) => !have.includes(f))}; not imported: ${have.filter((f) => !want.includes(f))}`);
    check(`${page}: the engine is preloaded`, html.includes('<link rel="preload" href="gen/effects.wasm" as="fetch" type="application/wasm" crossorigin>'));
  }
}
