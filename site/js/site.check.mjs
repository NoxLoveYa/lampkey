// Run `cargo xtask site` first, then `node site/js/site.check.mjs [group] [chrome]`. Without a group all of it runs; the
// groups (`pages`, `effects`, `presets`, `presets-more`) share nothing, and CI runs them at once.
// Serves site/ under /lampkey/ (as GitHub Pages does), loads the pages in headless Chrome with the
// real engine and fails on: an address that opens on another page or without its own title; a change of page that loads a
// document, the engine or the index; Back, Forward, a refresh or an old link that does not lead where it should; quick clicks
// that end on two pages; a key still held on a page that is gone; a page that scrolls on a desktop window; rounds of all pages
// that leave previews, contexts, listeners or elements behind; any console error, exception or failed request; a deep link or a malformed
// hash that does not open; a preset switch or a search that leaves previews behind; an engine clock that
// goes back; a key still held after the window loses focus; keys ignored after a click on a radio button;
// Back that leaves the page instead of closing the detail; a detail that speaks of the preset before while a file is on its way; a key
// released under Ctrl that stays down; previews left behind by pause and play; a board that shows nothing under reduced
// motion; a large keyboard deaf to keys, or a closed detail not done with, while the browser's late word on it is awaited;
// an app window without keys; preload lists that are not what the pages import; the space bar of a 60 % board not pressed by the Space key;
// a page of keyboard layouts that does not let one be picked or opened by its address, draws other keys than its file has,
// or reports a mistake to nowhere;
// an effects board that does not type by itself, or types on after a visitor's key, on pause, under reduced motion or once left;
// settings of an effect that change nothing, do not push their pair, do not come back to the default, show for an effect without
// them or push the page sideways on a phone;
// a key of the visitor's on a card, in the detail or on the effects board let go by a press the page makes itself; cards that stay blank; a ground
// that is flat, of one hue or without clean colour, on home or presets; a page whose board draws nothing, or lies over its text once WebGL is lost; an answer on the questions page that touches the board. A second view of the site holds
// every real preset max(2, ceil(264 / count)) times over (copied under new ids, in memory) so that more cards than the live
// limit are on screen.
// No dependencies: it talks to Chrome over the DevTools protocol (Node 22 has WebSocket).
// Chrome: the argument, else $CHROME_PATH, else the usual install of the OS. A run gives up after 540 s: CI runs one group each (`pages` took about 6 minutes there with the effects in it).
// SITE_CHECK_CPU_THROTTLE=<rate> runs every page <rate> times slower (a busy runner); 6 passes in about 260 s.
// SITE_SHOTS=<folder>: also save pictures of the Effects page there.
// The checks are in check/: harness.mjs (server, browser), router.mjs (addresses, navigation), boards.mjs (the
// keyboard on each page), keyboards.mjs (the drawings of all layouts), effects.mjs (the settings of effects), faults.mjs
// (what is late or fails), presets.mjs, ground.mjs and preloads.mjs.

import fs from 'node:fs';
import path from 'node:path';
import { GROUPS, PAGES, check, done, siteDir } from './check/harness.mjs';
import { boardChecks } from './check/boards.mjs';
import { effectSettingsChecks } from './check/effects.mjs';
import { faultChecks } from './check/faults.mjs';
import { keyboardChecks } from './check/keyboards.mjs';
import { preloadChecks } from './check/preloads.mjs';
import { presetsChecks, presetsMoreChecks } from './check/presets.mjs';
import { routerChecks } from './check/router.mjs';

const group = process.argv.slice(2).find((a) => GROUPS.includes(a));
const wanted = (name) => !group || group === name;
if (wanted('pages')) {
  preloadChecks();
  for (const { file } of PAGES) check(`${file} names no vendor (what is said of vendors comes from the catalog)`, !/wooting/i.test(fs.readFileSync(path.join(siteDir, file), 'utf8')));
  await routerChecks();
  await boardChecks();
  await faultChecks();
  await keyboardChecks();
}
if (wanted('effects')) await effectSettingsChecks();
if (wanted('presets')) await presetsChecks();
if (wanted('presets-more')) await presetsMoreChecks();
done();
