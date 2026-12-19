// led-setter palette: OKLCH source of truth for the mockup themes.
// Usage: node mockup/palette.mjs
// Writes the theme CSS and the accent table into index.html (between the palette/accents markers),
// writes COLORS.md, prints the contrast check and exits 1 if any pair misses its minimum.
import fs from 'node:fs';

const DIR = new URL('.', import.meta.url);

/* ---------- colour maths ---------- */
const enc = v => (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);
function oklchRaw(L, C, h) {
  const a = C * Math.cos((h * Math.PI) / 180), b = C * Math.sin((h * Math.PI) / 180);
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
}
// gamut clip: lower chroma until the colour fits sRGB
function oklch(L, C, h) {
  let c = C, rgb = oklchRaw(L, c, h);
  while (c > 0 && rgb.some(v => v < -1e-4 || v > 1 + 1e-4)) { c -= 0.002; rgb = oklchRaw(L, Math.max(c, 0), h); }
  return rgb.map(v => Math.round(Math.min(1, Math.max(0, enc(Math.min(1, Math.max(0, v))))) * 255));
}
const hex = c => '#' + c.map(v => v.toString(16).padStart(2, '0')).join('');
const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
const lin = v => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
const lum = h => { const [r, g, b] = rgb(h).map(lin); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
const ratio = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
// sRGB mix, the same as CSS color-mix(in srgb, a p%, b)
const mixHex = (a, b, p) => hex(rgb(a).map((v, i) => Math.round(v * p + rgb(b)[i] * (1 - p))));

/* ---------- tokens ---------- */
// [name, purpose]; order is the CSS and table order
const TOKENS = [
  ['desk', 'Behind the window (mockup page only; in the app: none)'],
  ['base', 'Elevation 0: window, title bar, nav rail, dialog footer'],
  ['layer', 'Elevation 1: content area, dialog body'],
  ['card', 'Elevation 2: cards, popover menus, empty-state box'],
  ['card-2', 'Elevation 3: hovered or selected row inside a card, notes, icon tiles'],
  ['ctl-bg', 'Button, input and select fill'],
  ['ctl-hover', 'Control hover fill; nav item hover'],
  ['ctl-press', 'Control pressed fill'],
  ['seg-bg', 'Segmented control track'],
  ['seg-on', 'Segmented control thumb (selected option)'],
  ['seg-line', 'Segmented thumb border (light only)'],
  ['line', 'Strong border: controls, dialogs, popovers, slider track'],
  ['line-2', 'Subtle border: cards, dividers, list rules'],
  ['tx', 'Primary text and icons'],
  ['tx-2', 'Secondary text: labels, meta, inactive nav'],
  ['tx-3', 'Tertiary text: hints, layer type, section captions'],
  ['tx-4', 'Disabled text (exempt from contrast rules)'],
  ['focus', 'Keyboard focus ring (2px, 2px offset)'],
  ['stage', 'Keyboard canvas backdrop (card around the keyboard)'],
  ['stage-hi', 'Centre of the canvas radial lift (circle gradient stage-hi to stage)'],
  ['plate', 'Keyboard case under the keys, mini previews'],
  ['key-off', 'Key-cap top when unlit'],
  ['key-off-side', 'Key-cap skirt when unlit (and lit-key skirt base)'],
  ['key-off-ink', 'Legend on an unlit key-cap'],
  ['ok', 'Success: Ready, Active, done steps'],
  ['warn', 'Warning: unsaved dot, update badge, guessed layout'],
  ['err', 'Danger: errors, delete, failed'],
  ['info', 'Info: neutral notices with a hue'],
  ['neutral', 'Neutral status chip (Not supported, Offline)'],
  ['on-warn', 'Text on a warn fill (badge)'],
  ['on-err', 'Text on an err fill (danger button)'],
  ['scrim', 'Dialog backdrop'],
  ['shadow', 'Popover, dialog and window shadow'],
];

const neutrals = (h, s) => Object.fromEntries(Object.entries(s).map(([k, v]) => [k, Array.isArray(v) ? hex(oklch(v[0], v[1], v[2] ?? h)) : v]));
const DARK_STATUS = { ok: [0.79, 0.15, 155], warn: [0.84, 0.145, 82], err: [0.73, 0.165, 22], info: [0.77, 0.11, 235] };

// Dark (default): deep navy ink, hue 264. Elevations step ~0.033 L, chroma 0.03-0.04.
// Light: the same hue at low chroma, so both read as one product.
const H = 264;
const THEMES = {
  dark: { label: 'Dark', scheme: 'dark', hue: H, desc: 'Deep navy ink (OKLCH hue 264, chroma 0.03-0.04), five even elevation steps', spec: {
    desk: [0.10, 0.02], base: [0.16, 0.032], layer: [0.192, 0.035], card: [0.225, 0.038], 'card-2': [0.258, 0.04],
    'ctl-bg': [0.245, 0.038], 'ctl-hover': [0.29, 0.042], 'ctl-press': [0.218, 0.036], 'seg-bg': [0.16, 0.032], 'seg-on': [0.32, 0.044], 'seg-line': 'transparent',
    line: [0.345, 0.044], 'line-2': [0.278, 0.04],
    tx: [0.95, 0.01], 'tx-2': [0.80, 0.03], 'tx-3': [0.72, 0.034], 'tx-4': [0.52, 0.034], focus: [0.95, 0.01],
    stage: [0.14, 0.018], 'stage-hi': [0.18, 0.026], plate: [0.115, 0.01], 'key-off': [0.23, 0.014], 'key-off-side': [0.17, 0.012], 'key-off-ink': [0.71, 0.02],
    ...DARK_STATUS, neutral: [0.75, 0.024], 'on-warn': [0.22, 0.04, 70], 'on-err': [0.2, 0.04, 22],
    scrim: 'rgba(3,5,12,.66)', shadow: '0 8px 16px rgba(0,2,8,.55)' } },
  light: { label: 'Light', scheme: 'light', hue: H, desc: 'Same navy hue (264) at low chroma: soft blue-grey chrome with near-white cards; the keyboard plate stays dark', spec: {
    desk: [0.905, 0.016], base: [0.955, 0.010], layer: [0.975, 0.007], card: [0.995, 0.002], 'card-2': [0.955, 0.011],
    'ctl-bg': [0.995, 0.002], 'ctl-hover': [0.96, 0.010], 'ctl-press': [0.932, 0.013], 'seg-bg': [0.935, 0.013], 'seg-on': [1, 0], 'seg-line': [0.87, 0.016],
    line: [0.865, 0.016], 'line-2': [0.915, 0.012],
    tx: [0.235, 0.025], 'tx-2': [0.43, 0.03], 'tx-3': [0.49, 0.028], 'tx-4': [0.68, 0.018], focus: [0.235, 0.025],
    stage: [0.93, 0.012], 'stage-hi': [0.965, 0.008], plate: [0.235, 0.012], 'key-off': [0.32, 0.012], 'key-off-side': [0.255, 0.01], 'key-off-ink': [0.78, 0.012],
    ok: [0.47, 0.13, 155], warn: [0.485, 0.12, 60], err: [0.5, 0.19, 27], info: [0.475, 0.14, 250], neutral: [0.49, 0.026],
    'on-warn': '#ffffff', 'on-err': '#ffffff',
    scrim: 'rgba(18,24,42,.38)', shadow: '0 8px 16px rgba(20,28,52,.16)' } },
};
for (const t of Object.values(THEMES)) t.v = neutrals(t.hue, t.spec);

/* ---------- accents: one fill per scheme family, hover/press as L steps ---------- */
// d: dark themes (dark ink on a light fill), l: light theme (white ink on a deep fill)
const ACC = [
  { n: 'Azure', d: [0.75, 0.13, 245], l: [0.505, 0.16, 255], why: 'Default. Windows 11 system-accent family, calm, reads as UI not as LED light' },
  { n: 'Mono', d: [0.93, 0.006, H], l: [0.27, 0.02, H], why: 'No hue at all: the keyboard is the only colour on screen' },
  { n: 'Mint', d: [0.8, 0.13, 168], l: [0.5, 0.1, 172], why: 'Cool green' },
  { n: 'Amber', d: [0.82, 0.14, 70], l: [0.52, 0.13, 55], why: 'Warm, close to the old Carbon orange but softer' },
  { n: 'Rose', d: [0.765, 0.15, 12], l: [0.52, 0.19, 12], why: 'Warm red-pink' },
];
const DARK_INK = hex(oklch(0.19, 0.03, H));
for (const a of ACC) {
  const [L, C, h] = a.d, [l, c, lh] = a.l, mono = a.n === 'Mono';
  a.dark = { a: hex(oklch(L, C, h)), h: hex(oklch(Math.min(L + 0.05, 0.98), C, h)), p: hex(oklch(L - 0.07, C, h)), ink: DARK_INK };
  a.light = { a: hex(oklch(l, c, lh)), h: hex(oklch(mono ? l + 0.07 : l - 0.05, c, lh)), p: hex(oklch(mono ? l - 0.05 : l - 0.09, c, lh)), ink: '#ffffff' };
}

/* ---------- contrast checks ---------- */
const TEXT_SURF = ['base', 'layer', 'card', 'card-2', 'ctl-bg', 'ctl-hover', 'seg-bg', 'stage'];
const rows = [], fails = [];
function check(theme, what, fg, bgs, min) {
  let worst = Infinity, on = '';
  for (const [name, bg] of bgs) { const r = ratio(fg, bg); if (r < worst) { worst = r; on = name; } }
  rows.push({ theme, what, min, worst, on });
  if (worst < min) fails.push(`${theme}: ${what} ${worst.toFixed(2)} on ${on} (< ${min})`);
}
for (const [id, t] of Object.entries(THEMES)) {
  const v = t.v, S = names => names.map(n => [n, v[n]]);
  check(id, 'tx', v.tx, S([...TEXT_SURF, 'seg-on', 'ctl-press']), 4.5);
  check(id, 'tx-2', v['tx-2'], S([...TEXT_SURF, 'ctl-press']), 4.5);
  check(id, 'tx-3', v['tx-3'], S(TEXT_SURF), 4.5);
  for (const k of ['ok', 'warn', 'err', 'info', 'neutral']) {
    check(id, `${k} text`, v[k], S(TEXT_SURF), 4.5);
    check(id, `${k} chip (14% tint)`, v[k], ['base', 'layer', 'card'].map(s => [s + '+tint', mixHex(v[k], v[s], 0.14)]), 4.5);
    check(id, `tx on ${k} banner (12% tint)`, v.tx, [['card+tint', mixHex(v[k], v.card, 0.12)]], 4.5);
  }
  check(id, 'on-warn on warn', v['on-warn'], [['warn', v.warn]], 4.5);
  check(id, 'on-err on err', v['on-err'], [['err', v.err]], 4.5);
  check(id, 'focus ring (3:1)', v.focus, S([...TEXT_SURF, 'seg-on', 'ctl-press']), 3);
  check(id, 'key-off-ink on key-off', v['key-off-ink'], [['key-off', v['key-off']]], 4.5);
  check(id, 'ok check dot (3:1)', v.base, [['ok', v.ok]], 3);
  const fam = t.scheme === 'light' ? 'light' : 'dark', tint = fam === 'light' ? 0.10 : 0.16;
  for (const a of ACC) {
    const x = a[fam];
    check(id, `${a.n} accent text`, x.a, S(TEXT_SURF), 4.5);
    check(id, `${a.n} on-accent ink`, x.ink, [['accent', x.a], ['hover', x.h], ['press', x.p]], 4.5);
    check(id, `${a.n} accent fill vs surface (3:1)`, x.a, S(TEXT_SURF), 3);
    check(id, `${a.n} accent-plate (key focus, marquee) vs plate (3:1)`, a.dark.a, [['plate', v.plate], ['key-off', v['key-off']]], 3);
    check(id, `${a.n} accent text on selection tint`, x.a, ['card', 'layer', 'ctl-bg'].map(s => [s + '+tint', mixHex(x.a, v[s], tint)]), 4.5);
  }
}

/* ---------- write index.html blocks ---------- */
const order = TOKENS.map(t => t[0]);
const groups = [['desk', 'base', 'layer', 'card', 'card-2'], ['ctl-bg', 'ctl-hover', 'ctl-press', 'seg-bg', 'seg-on', 'seg-line'], ['line', 'line-2', 'tx', 'tx-2', 'tx-3', 'tx-4', 'focus'],
  ['stage', 'stage-hi', 'plate', 'key-off', 'key-off-side', 'key-off-ink'], ['ok', 'warn', 'err', 'info', 'neutral', 'on-warn', 'on-err'], ['scrim', 'shadow']];
if (groups.flat().length !== order.length) throw new Error('token groups out of sync');
const css = Object.entries(THEMES).map(([id, t]) => `/* ${t.label}: ${t.desc}. */\n[data-theme=${id}]{color-scheme:${t.scheme};\n` +
  groups.map(g => '  ' + g.map(k => `--${k}:${t.v[k]};`).join(' ')).join('\n') + '}').join('\n');
const js = 'const ACCENTS = [\n' + ACC.map(a => `  { n: "${a.n}", c: "${a.dark.a}", d: ${JSON.stringify(a.dark)}, l: ${JSON.stringify(a.light)} },`).join('\n') + '\n];';
const htmlPath = new URL('index.html', DIR);
let html = fs.readFileSync(htmlPath, 'utf8');
const put = (src, a, b, body) => { const i = src.indexOf(a), j = src.indexOf(b); if (i < 0 || j < i) throw new Error('marker missing: ' + a); return src.slice(0, i + a.length) + '\n' + body + '\n' + src.slice(j); };
html = put(html, '/* palette:begin (generated by palette.mjs) */', '/* palette:end */', css);
html = put(html, '/* accents:begin (generated by palette.mjs) */', '/* accents:end */', js);
fs.writeFileSync(htmlPath, html);

/* ---------- write COLORS.md ---------- */
const ids = Object.keys(THEMES);
const f2 = n => n.toFixed(2);
let md = `# led-setter colours

Generated by \`node mockup/palette.mjs\` from OKLCH specs; edit the specs there, not this file. Hex values are what the Slint build copies.
Mockup CSS: \`--<token>\` on \`[data-theme=<id>]\` in \`index.html\`.

## Direction

- **Dark** (default): ${THEMES.dark.desc}. **Light**: ${THEMES.light.desc}. Same token names, same accent family.
- **The keyboard is the star.** The canvas (\`stage\`, \`plate\`, \`key-off\`) is the darkest, least chromatic area of the window (plate chroma 0.01-0.012), so saturated RGB keys get the most luminance and chroma contrast and no tinted surround shifts their hue. The canvas has no accent glow; \`stage-hi\` is a neutral radial lift (centred circle, Slint-safe).
- **Accent** is used only on actions and selection, never around the keys. Default Azure sits at OKLCH chroma 0.13-0.16 (not neon), in the Windows 11 accent family. Mono drops hue entirely.
- Elevation: base < layer < card < card-2, about +0.033 OKLCH L per step in dark themes. Light: chrome (base) is soft grey-blue, content (layer) lighter, cards near-white; card-2 is the hover/selected step inside a card.

## Tokens: Dark and Light

| Token | Dark | Light | Purpose |
|---|---|---|---|
${TOKENS.map(([k, p]) => `| \`${k}\` | \`${THEMES.dark.v[k]}\` | \`${THEMES.light.v[k]}\` | ${p} |`).join('\n')}

## Accents

\`accent\` fills primary buttons, switches, sliders, indicators; \`accent-fg\` (= \`accent\`) is accent text and icons; \`on-accent\` is text on a fill. Selection tint (\`accent-tint\`): accent at 16 % (dark) or 10 % (light) over the surface. \`accent-plate\` (key focus ring, selection marquee) is always the dark accent value, because the keyboard plate is dark in every theme.

| Accent | Dark accent | hover | pressed | on-accent | Light accent | hover | pressed | on-accent | Note |
|---|---|---|---|---|---|---|---|---|---|
${ACC.map(a => `| ${a.n} | \`${a.dark.a}\` | \`${a.dark.h}\` | \`${a.dark.p}\` | \`${a.dark.ink}\` | \`${a.light.a}\` | \`${a.light.h}\` | \`${a.light.p}\` | \`${a.light.ink}\` | ${a.why} |`).join('\n')}

Fixed colours outside the tokens: selected key ring \`#ffffff\` + \`#000000d9\` (works on any key colour), layout-check lit key \`#ffd23f\`, Windows tray chrome (system, not themed).

## Contrast (WCAG 2.x, worst case over the listed surfaces)

Text surfaces checked: ${TEXT_SURF.map(s => '`' + s + '`').join(', ')} (plus \`seg-on\` and \`ctl-press\` where that text appears). Minimum 4.5 for text, 3 for the focus ring and accent fills.

| Check | min | ${ids.map(i => THEMES[i].label).join(' | ')} |
|---|---|${ids.map(() => '---').join('|')}|
${[...new Set(rows.map(r => r.what))].map(w => `| ${w} | ${rows.find(r => r.what === w).min} | ${ids.map(i => { const r = rows.find(x => x.theme === i && x.what === w); return f2(r.worst) + (r.worst < r.min ? ' FAIL' : ''); }).join(' | ')} |`).join('\n')}
`;
fs.writeFileSync(new URL('COLORS.md', DIR), md);

console.log(`${rows.length} checks, ${fails.length} fail`);
for (const f of fails) console.log('FAIL', f);
for (const i of ids) { const r = rows.filter(x => x.theme === i); const w = r.reduce((a, b) => (b.worst / b.min < a.worst / a.min ? b : a)); console.log(`${i}: tightest ${w.what} ${f2(w.worst)} on ${w.on}`); }
process.exit(fails.length ? 1 : 0);
