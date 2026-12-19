# led-setter style mockup

Open `index.html` in any modern browser (double-click, no server or build step). This is a clickable **style mockup**, not the app: the real app is Rust + Slint, and nothing here talks to a keyboard. One self-contained file: inline CSS, vanilla JS, inline SVG icons, system fonts (Segoe UI Variable).

## What is on the page

- **The window** (1100×700, or 900×600 minimum): custom title bar with the device switcher, icon nav rail, and the five screens from `docs/ARCHITECTURE.md` section 11 (Lighting, Profiles, Devices, Settings, About) plus the install, layout-check and confirm dialogs.
- **Mockup controls** (right, not part of the app): theme, accent, density, window size, motion, a "No keyboard" switch, buttons that open the install and layout-check dialogs, and the open dialog's state. Choices are kept in localStorage under `led-setter-mockup-v2`; "Reset" restores the demo data.
- **Tray (Windows)**: the tray menu with its Profiles submenu, the taskbar strip, and the "new keyboard" toast.

## Themes

The main pair is **Dark** (default) and **Light**: one token set, same names, same accent family. **Dark B** and **Dark C** are alternative dark directions kept only for comparison.

| Theme | Direction |
|---|---|
| Dark (default) | Cool slate, hue-tinted neutrals with even elevation steps |
| Light | Same slate hue: soft grey-blue chrome, near-white cards; the keyboard plate stays dark |
| Dark B (alternative) | Deep navy ink, darker and more dramatic |
| Dark C (alternative) | Warm umber charcoal |

The keyboard canvas is the darkest, least chromatic area in every theme, with no accent glow, so the RGB keys carry the colour. Accents: Azure (default), Mono, Mint, Amber, Rose, each with a dark-scheme and a light-scheme value. Density: comfortable or compact.

Colours come from `palette.mjs` (OKLCH specs). `node palette.mjs` rewrites the theme CSS and accent table in `index.html`, regenerates `COLORS.md` (token tables and contrast ratios for the Slint build) and exits 1 if any pair misses WCAG AA.

## Query parameters (for screenshots)

| Param | Values |
|---|---|
| `theme` | `dark`, `light`, `dark-b`, `dark-c` |
| `accent` | `0`..`4` (Azure, Mono, Mint, Amber, Rose) |
| `density` | `comfortable`, `compact` |
| `size` | `min` (900×600) |
| `motion` | `reduced` |
| `screen` | `lighting`, `profiles`, `devices`, `settings`, `about` |
| `dialog` | `install`, `layout`, `confirm` |
| `state` | install: `review`, `downloading`, `verifying`, `installed`, `failed`; layout: `1`, `2`, `3`, `done`, `manual` |
| `device` | `none`, `d1`..`d6` |
| `dirty` | `1` (unsaved changes) |
| `tool` | `select`, `brush`, `pick` |
| `layer` | a layer type, such as `wave` or `paint`: selects that layer |
| `menu` | `device`, `profile`, `addlayer` |

Example: `index.html?theme=light&dialog=install&state=downloading`.

## Motion

Tokens are defined once in `:root`: `--ease-out: cubic-bezier(0.22,1,0.36,1)`, `--dur-fast: 120ms` (hover, press, focus ring, key paint), `--dur: 200ms` (toggles, segmented thumb, chips, rows, progress), `--dur-slow: 280ms` (screens, dialogs, menus, toasts). Only opacity, transform and colors animate. `prefers-reduced-motion` or Motion = Reduced sets all durations to 0 and pauses the preview.

## Key presses (live preview)

Real `keydown`/`keyup` on the page stand in for the daemon's `KeyEvent` stream (`docs/ARCHITECTURE.md`, "Keypress input source"). Each key cap sinks 2px with a darker top face in `--dur-press` (60ms), stays down while held and rises in `--dur-release` (140ms). Reactive layers (ripple, key fade) light the key on press, hold it at full light and fade it (ease-out) from release; the ripple leaves the pressed key. A hint under the canvas shows while a visible reactive layer exists. Profiles without one only animate the caps. Preview minis on the Profiles screen keep a scripted demo.

Capture rule: only while the Lighting screen is visible, a keyboard is selected and no dialog is open. Presses are ignored while focus is in a text field, select or textarea. `e.repeat` is ignored, held keys are released on window blur, tab hide and leaving the screen. Nothing is `preventDefault`ed, so Tab, scrolling and the focused-control keys behave normally. `KeyboardEvent.code` maps to every layout key except Fn.

## Slint notes

The software renderer has no scale, rotation, blur, filters or inner shadows. The dialog "scale from 0.96" and the progress fill's `scaleX` are CSS stand-ins: in Slint, animate width/height (or fall back to fade + slide). Slint's radial gradient is circle-only, so the canvas lift (`stage-hi` to `stage`) is a centred circle. Details are in the comment at the top of `index.html`.

## Screenshots

`shots/` holds Playwright Chromium captures of every screen, dialog state and menu in Dark; Lighting, Profiles, Devices, Settings, Install and Delete dialogs in Light (`*-light.png`); Lighting and Install in Dark B and Dark C (`*-dark-b.png`, `*-dark-c.png`); compact density; and the main screens at 900×600.
