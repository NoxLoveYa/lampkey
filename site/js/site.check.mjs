// Run `cargo xtask site` first, then `node site/js/site.check.mjs [chrome]`.
// Serves site/ under /led-setter/ (as GitHub Pages does), loads both pages in headless Chrome with the
// real engine and fails on: any console error, exception or failed request; a deep link or a malformed
// hash that does not open; a preset switch or a search that leaves previews behind; an engine clock that
// goes back; a key still held after the window loses focus; keys ignored after a click on a radio button;
// Back that leaves the page instead of closing the detail; a detail that speaks of the preset before while a file is on its way; a key
// released under Ctrl that stays down; previews left behind by pause and play; a board that shows nothing under reduced
// motion; an app window without keys; preload lists that are not what the pages import; the space bar of a 60 % board not pressed by the Space key;
// a key of the visitor's on a card or in the detail let go by a press the page makes itself; cards that stay blank; a ground
// that is flat, of one hue or without clean colour, on either page; a board of the home page that draws nothing. A second view of the site holds
// some 260 presets (the real ones, copied under new ids, in memory) so that more cards than the live limit are on screen.
// No dependencies: it talks to Chrome over the DevTools protocol (Node 22 has WebSocket).
// Chrome: the argument, else $CHROME_PATH, else the usual install of the OS. Gives up after 240 s.
// SITE_CHECK_CPU_THROTTLE=<rate> runs every page <rate> times slower (a busy runner); 6 passes in about 150 s.
// The checks are in check/: harness.mjs (server, browser), presets.mjs, home.mjs, ground.mjs and preloads.mjs.

import fs from 'node:fs';
import path from 'node:path';
import { check, done, siteDir } from './check/harness.mjs';
import { homeChecks } from './check/home.mjs';
import { preloadChecks } from './check/preloads.mjs';
import { presetsChecks } from './check/presets.mjs';

preloadChecks();
for (const file of ['index.html', 'presets.html']) check(`${file} names no vendor (what is said of vendors comes from the catalog)`, !/wooting/i.test(fs.readFileSync(path.join(siteDir, file), 'utf8')));
await presetsChecks();
await homeChecks();
done();
