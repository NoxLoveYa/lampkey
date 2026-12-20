# Lighting v2: compact side panel and layer presets

Status: **built** (branch `lighting-data`, 2026-12-20). This file covers the Lighting view's right side: the layer list, the
inspector, the add-layer gallery, and the layer presets. Once built, it replaces `UX.md` §2.1, §2.4 and
§2.5, and `PRESETS.md` §1 "Built-ins", §4.3 and §4.4 (see [§10](#10-docs-to-update-when-built)).

- Mockup: `mockup/lighting.html` (`?state=wave3|wave16|static|color|presets|save|gallery|gallery-presets|rows|drag`,
  `&theme=light`, `&size=min` for 900×600).
- Shots: `mockup/shots/lighting-v2-*.png`, real size. Side-by-sides with the current build:
  `lighting-v2-compare-{wave3,wave16,gallery,900x600,gallery-owner,rows-owner}.png`.

## 1. Decisions

| Topic | Rule |
|---|---|
| Layer presets | They are the existing **effect presets** (`kind: "effect"`, one layer). There is no second preset system. Built-in, Yours and Downloaded presets all work. |
| Global | "Save layer as preset" writes to Yours (`%APPDATA%\led-setter\presets\<slug>.json`). Every profile can use it. |
| Where presets show | (1) The **Preset** combobox in the inspector applies a preset to the selected layer. (2) The gallery's **Presets** tab adds a new layer. (3) The Presets view, unchanged. |
| One click applies | The preset's whole effect: type, colours, speed and direction. It keeps the layer's mask, enabled flag, opacity and brightness. See [§4.2](#42-apply). |
| Colours only | "Colors from other effects" in the same menu copies only a preset's colour list onto the layer. This is the "custom colour profile per layer" use. |
| Built-ins | 31 effect presets, 4–8 per effect. They are data files in `presets/effect/`. `BUILTIN_LIMIT` goes from 8 KiB to 16 KiB. |
| Rename and delete | Only for Yours, from the menu row. Rename rewrites `name` in the same file. Delete has a toast with Undo. |
| Colour editing | Swatches stay in the inspector. The SV/hue picker moves to a popover over the stage, so the inspector fits with no scrolling. |
| Formats | No file or IPC change. The one constant change is `BUILTIN_LIMIT`, so the schema is not bumped. |

Why effect presets: they already have storage, validation, sharing, a Save dialog and a gallery tab. A
colour-set library would duplicate that and lose speed and direction. Colours-only apply covers that case.

## 2. Layout

The side panel becomes **one card**: the Layers section, a 1 px `line-2` divider, then the inspector.
Today it is two cards with two headers and two paddings. The screen never scrolls. Only these parts
scroll: the layer list (from the 5th row, or the 4th in compact), the preset menu and the gallery Presets
list.

Compact means a window height under 650 px, so 900×600 is compact. The side panel width stays as today:
320 px, or 280 px under 1000 px of content width.

| Part | Normal | Compact |
|---|---|---|
| Section header (Layers, Add a layer) | 44 px; title 13/700; count 12 `tx-3`; Add button 28 px `sm` | 40 px |
| Layer row | 36 px, 38 px pitch, radius 6, list padding 0 6 6 | 34 px, 36 px pitch |
| Visible rows before the list scrolls | 4 | 3 |
| Row parts | grip 14, eye 24, thumb 20 (radius 5), name 13/600 + sub 11.5 `tx-3`, actions 3 × 24 | same |
| Inspector padding / gap | 10 16 12 / 10 | 8 14 10 / 8 |
| Inspector header | 40 px: thumb 28 (radius 7), name 14/600, effect type 12 `tx-3` inline | same |
| Label column (Preset, Speed…) | 72 px | 64 px |
| Preset combobox | 32 px, strip 34×12, chevron; bookmark button 32×32 | same |
| Swatch | 24 px, radius 6, gap 8; 9 per row at 320 px, 8 per row at 280 px. 16 colours = 2 rows | same |
| Gradient strip + direction | one 26 px row: strip 8 px tall, flex; direction segmented 4 × 24 px | same |
| Slider row | 28 px; value column 40 px, right-aligned, tabular | 24 px; 38 px |
| Colour popover | 252 px wide, padding 10 12 12, SV 120 px tall, hue 12 px, hex row 28 px, recents 18 px | same |
| Preset menu | width of the side panel − 16; rows 32 px; group header 26 px; list ≤ 296 px, clamped to window bottom − 8 | same |
| Gallery tile | 2 columns, gap 8, grid padding 12; tile 96 px = art band 50 + name 13/600 + desc 12 | gap 6, padding 10, tile 80, art 40 |
| Gallery preset row | 40 px; thumb 56×24 | same |

Measured fit, from the mockup at the sizes above:

| Window, state | Inspector content bottom → card bottom |
|---|---|
| 1100×700, Wave, 3 colours, 3 layers | 120 px free |
| 1100×700, Wave, 16 colours, 3 layers | 70 px free; 32 px with 4+ layers |
| 900×600, Wave, 16 colours, 3+ layers | about 2 px free. This is the binding case. |
| 900×600, gallery, 8 tiles and footer | fits with no scroll |

The inspector keeps its `ScrollView` only as a safety net. The shot test asserts that no state above
shows a scrollbar ([§9](#9-build-plan-two-developers), B6).

Tokens: all colours come from `theme.slint` (`card`, `card-2`, `line`, `line-2`, `ctl-bg`, `ctl-hover`,
`seg-bg`, `seg-on`, `tx`, `tx-2`, `tx-3`, `tx-4`, `accent`, `accent-fg`, `accent-tint`, `warn`). New tokens:

```slint
// theme.slint additions
out property <length> row-h: compact ? 34px : 36px;      // layer row
out property <length> sec-h: compact ? 40px : 44px;      // section header
out property <length> label-w: compact ? 64px : 72px;    // inspector label column
out property <length> slider-h: compact ? 24px : 28px;
out property <length> swatch: 24px;
out property <color> pop-shadow: dark ? #00020899 : #141c3429;  // drop-shadow, offset-y 8px, blur 16px
out property <color> grip: dark ? #5f697d : #868c98;      // layer-row drag handle at rest (≥ 3:1 on card)
in-out property <bool> compact;                           // set by lighting.slint: window height < 650px
```

## 3. Components, per file

### 3.1 `lighting.slint`
- The side panel is one `Rectangle` (`card`, radius 10, 1 px `line-2`). It holds
  `VerticalLayout { LayersSection; Divider; Inspector (vertical-stretch: 1) }`. The gallery pane stays in
  the same slot with the existing slide: opacity and x 12→0, 280 ms.
- **Colour popover**: a plain overlay `Rectangle`, not a `PopupWindow`, so that a click on a key can
  still reach the canvas for the eyedropper. It is a child of `LightingView`, drawn last. It is placed
  at `x = side.x - 252px - 8px`, and `y = clamp(swatch.y - 40px, 16px, root.height - self.height - 24px)`.
  It shows when `Model.color-pop-open`.
- Set `Theme.compact = root.height < 650px`.

### 3.2 `layers.slint`
- `LayersCard` becomes `LayersSection`: no card of its own. The header is "Layers", "3 of 16", a
  spacer, then **Add** (`sm`, plus icon).
- Row height `Theme.row-h`, pitch +2. The thumb is 20 px. Eye and action buttons are 24 px.
- The visible row count is 4 (3 in compact), then a `ScrollView`. The drag pitch constant changes from
  46 px to `row-h + 2px`.
- Row content and the covered hint (`warn` sub-line) are as `UX.md` §2.5.

**Drag handle** (owner note; shots `lighting-v2-rows[-light].png`, `-drag[-light].png`,
`-compare-rows-owner.png`):
- **Why it is invisible today:** the grip and its drag exist (`layers.slint`), but `Icons.grip` is six
  zero-length `v.01` strokes in `tx-4`, which the software renderer draws as near-nothing.
- **Fix:** draw the grip as six filled dots, not a `Path`. Each dot is a `Rectangle` of 3×3 px with
  radius 1.5, in 2 columns × 3 rows, with a 3 px column gap and a 2 px row gap (9×13 px in total). It is
  centred in the 16 px column at the row's left edge, before the eye.
- **Visible always**, not only on hover. A handle that appears only on hover can't tell a mouse user
  that the rows move.
  - The tint is the new token `grip` at rest: dark `#5f697d` (3.1:1 on `card`), light `#868c98`
    (3.4:1). This meets WCAG 1.4.11 (3:1 for UI parts). `tx-4` in the light theme is 2.9:1, so it is not
    used.
  - On row hover or selection the tint is `tx-2`, and while held it is `tx`.
  - When the list has one layer, the grip is hidden: there is nothing to reorder.
- Cursor: `MouseCursor.grab` on the grip and `MouseCursor.grabbing` while held. Today it is `move`.
- Tooltip on the grip: "Drag to reorder · Alt+↑/↓".
- **While dragging:** the held row has a `card-2` fill and a drop shadow (offset-y 4, blur 8, `#00000073`)
  and follows the pointer. The rows it passes slide one pitch in 200 ms, as today. The drop target is
  `round((index * pitch + dy) / pitch)`, and the drop calls `move-layer(from, to)`, as today.
- **Up / Down / Remove:** always the three buttons together, shown on row hover, selection, focus or
  hold, as today. At the top the ↑ is **disabled, not hidden**, and the same for ↓ at the bottom: tint
  `tx-4` at opacity 0.7. The group never shows a lone arrow.
  - The buttons stay because they are the visible, pointer-only way to reorder for users who can't drag
    precisely.
  - Keyboard reorder is Alt+↑/↓ on a focused row (it exists today in `LayerRowView`'s `KeyScope`). After
    a move, focus follows the row.
- Accessible: the row label adds ", position 2 of 3". The grip stays `AccessibleRole.none`.

### 3.3 `inspector.slint`
- **Header**: thumb 28 px plus `NameField` (14/600). The effect type shows inline after the name only
  when the name differs from it. This is unchanged in logic.
- **Preset row** (every layer but Paint): label, `PresetCombo` (new, §3.5), and a bookmark
  `IconButton` with tooltip "Save as preset…". This replaces the "Save layer as preset…" button.
- **Colors** ("Colors 3 of 16"): swatches 24 px with a "+" add swatch. Select, reorder, ×, Delete and
  Alt+arrows stay as `UX.md` §2.4. **Clicking a swatch opens the colour popover**; clicking the open
  swatch again closes it. The "Rainbow" button is removed: Rainbow is now the first Wave preset and
  appears under "Colors from other effects".
- **Strip line**: the gradient strip (8 px) and `DirectionControl` (4 × 24 px) sit in one row. The
  separate "Direction" row is removed. Direction shows for Wave always, and for Static at 2+ colours.
- **Sliders**: Speed (Wave, Spectrum, Breathing, Ripple, Fade), Brightness, Opacity, in `Theme.slider-h`
  rows.
- **Reactive layers**: the privacy note (12 px, `card-2` box, lock icon) under the sliders.
- **Paint layer**: there is no Preset row. The brush `ColorPicker` stays inline, since paint has no
  swatch list and the space is free.
- Strips use the existing `[StripStop]` segments (`color_list::strip_pairs`). Slint gradients need a
  fixed stop count, so an N-colour gradient is drawn as N−1 two-stop rectangles, as today.

### 3.4 `picker.slint`
- `ColorPicker` gets `in property <bool> popover`. When set, it uses SV 120 px tall and a full-width hue
  bar, with a title row "Color 2 of 3", remove (trash, off at 1 colour) and close (×).
- The hex field, eyedropper and recents stay. The eyedropper is one-shot, as today. While it is armed,
  the popover stays open and a key click picks the colour.

### 3.5 `preset-menu.slint` (new)
- `PresetCombo`: a 32 px button showing a strip, the current preset's name (or "Custom" in `tx-2`) and a
  chevron. It has the `accent` border while open. It opens `PresetMenu`.
- `PresetMenu`: a `PopupWindow` under the combo, at the side panel's width − 16. Its parts:
  - Groups **Yours**, **Downloaded** and **Built in**, each with a 26 px header ("YOURS 1", 11/700,
    letter-spacing 0.05em). A group is hidden when empty.
  - Rows are 32 px: a 40×12 strip and the name. The current row has an `accent-tint` fill and a check.
    On a Yours row, hover or focus shows rename (pencil) and delete (trash) as 24 px buttons.
  - The last list row is "Colors from other effects  23". It swaps the list, in place, to the other
    effects' presets grouped by effect, with a "‹ Wave presets" row at the top.
  - Footer (1 px `line-2` top): **Save as preset…** and **All presets →**. The second opens the Presets
    view filtered to Effects (`PRESETS.md` §4.1).
  - The list is a `ScrollView` with `max-height: min(296px, window-bottom − 8 − footer)`.
- Rename is inline: the row turns into a `TextInput`. Enter commits, Esc cancels. An error such as
  "Use 1 to 64 characters" shows under it in `err` 12 px.

### 3.6 `gallery.slint`
Fixes the owner's points in `lighting-v2-compare-gallery-owner.png`:

| Owner screenshot (now) | v2 |
|---|---|
| The first tile's selection ring is clipped under the tabs | 12 px grid padding below the tabs; the focus ring is drawn inside the tile (2 px `accent-fg` border on an overlay) |
| Tiny, low-contrast keyboard thumbnails (≈70×27) | Full-width art band 50 px (40 compact) on `#05080f` in both themes; the board drawn at ≈132×44 |
| The list scrolls for only 7 effects | 2-column grid; 7 effects + "From a preset" fit with no scroll at 1100×700 and 900×600 |
| The hint paragraph and the privacy callout take room | The hint is gone (the D1 placement rule needs no reading before a pick). Privacy is a one-line footer plus a lock badge on the reactive tiles. |
| "2 of 16" unexplained | "3 of 16 layers" |
| Tabs and rows off-grid | Tabs, grid and footer share the 12 px inset |

- `GalleryTile`: radius 8, `card-2`. Hover `ctl-hover` + 1 px `line`; press `ctl-press`.
  - Art band: thumbnail image, `image-fit: contain`, centred. A lock badge (18 px circle,
    `#000000a0`, 11 px lock) sits top-right on Ripple and Fade.
  - Text padding 6 10 0: name, then desc. Descriptions (≤ 16 characters, so they fit 280 px):
    Static "One solid color", Paint "Paint by hand", Breathing "Fades in and out", Wave "Colors roll by",
    Spectrum "Cycles all hues", Ripple "Rings on presses", Fade "Glow, then fade".
  - Order as `EffectKind::ALL`. Group headers are removed; the lock badge marks "reacts to typing".
- The 8th tile, **From a preset** ("Pick from 31"), shows three stacked strips. It switches to the
  Presets tab.
- The tab label is "Presets 31": the count of local effect presets (the 2 built-in profile presets are not effects).
- **Presets tab**: grouped **by effect** (STATIC COLOR 7, WAVE 9, …), not by source. Inside a group:
  Yours first (with a "Yours" `accent-tint` chip), then Downloaded, then Built in, each by name.
  - Rows are 40 px with a 56×24 board thumb, the name and "3 colors · 1.2×".
  - Footer "All presets →".
- Grid placement: `for option[i] in options: GalleryTile { x: mod(i, 2) * (w + gap); y: floor(i / 2) * (h + gap); }`.
  This uses no `GridLayout`, because `for` inside `GridLayout` cannot place by computed row and column.

### 3.7 `save-preset.slint`
`SavePresetDialog` gets `in property <bool> layer-only`. It is set when the dialog opens from the
inspector. In this mode:
- The width is 440 and the "What to save" cards are hidden.
- The title is "Save as preset", with "Keeps this layer's effect, colors, speed and direction. Use it
  from any profile."
- The preview is a 120×44 board plus "Wave · 16 colors / Speed 1.0× · rolls right. Works on any
  keyboard." (or "Made for <layout>: N keys" when masked).
- The fields are Name, then a "Details for sharing" disclosure (collapsed) holding author, description
  and tags.
- Footer: Export file…, Cancel, **Save preset**.

The 600 px mode from the Profiles detail is unchanged.

### 3.8 Rust side (`crates/gui/src`)

```rust
// presets.rs
impl Store {
    /// Rewrites `name` in the entry's own file (atomic). The file name and key stay, so references hold.
    pub fn rename(&self, entry: &Entry, name: &str) -> io::Result<Entry>;
}
```

```slint
// presets-model.slint additions
export struct LayerPresetRow { key: string, name: string, group: int /* 0 yours, 1 downloaded, 2 built-in, 3 other effect */,
                               kind: LayerKind, strip: [StripStop], yours: bool }
in property <[LayerPresetRow]> layer-presets;        // selected layer's kind, grouped, in menu order
in property <[LayerPresetRow]> other-color-presets;  // every other non-paint kind, grouped by kind
in property <int> layer-preset-current: -1;          // index in layer-presets; -1 = "Custom"
callback apply-layer-preset(string);                 // key
callback apply-layer-colors(string);                 // key
callback rename-preset(string, string) -> string;    // key, name -> error text or ""
callback delete-preset(string);
```

- `layer-preset-current` matches by value: the first preset whose `layers[0].effect == layer.effect`.
  The comparison uses `PartialEq`; applied values are copied, so they match exactly. No preset id is
  stored in the profile.
- `TILE_SIZE` (`app/anim.rs`) becomes `(132, 44)`, plus `(118, 36)` for compact. Preset row thumbs are
  `(56, 24)`.
- `fill_rainbow` (`app/layers.rs`) is replaced by `apply-layer-colors("builtin/rainbow")`. Both go
  through `edit_colors`.

## 4. Presets

### 4.1 Lists
- Inspector menu: presets of the selected layer's effect, from Yours, Downloaded (in the local cache)
  and Built in. There is no network.
- Gallery Presets tab: every local effect preset, grouped by effect (§3.6).
- A preset this build can't read ("Needs led-setter X", `PRESETS.md` §2) is listed greyed and can't be
  picked.

### 4.2 Apply
Picking a preset in the inspector replaces the selected layer's `effect` with `preset.layers[0].effect`.

| Field | Result |
|---|---|
| `effect` (type, colours, speed, direction) | from the preset |
| `mask`, `enabled`, `opacity`, `brightness` | kept |
| `name` | becomes the preset's name if the layer's name is empty or equals the name of the preset it matched before; otherwise kept (the user renamed it) |
| A Paint preset, or a preset with a mask | not offered in the inspector; the gallery adds it as a new layer, as today |

- **Colours only** ("Colors from other effects"): only the colour list is replaced, through
  `edit_colors`. The effect, speed, direction and name stay. The combo then shows "Custom", unless the
  result happens to match a preset.
- The change goes into the draft like any edit: live preview, Unsaved, and Revert. A toast "Applied
  Synthwave · Undo" restores the previous `Layer` value. Undo is one level and lasts until the next edit.
- Gallery Presets tab: adds a new layer by the D1 rule, as `PRESETS.md` §4.2. This is unchanged.

### 4.3 Save, rename, delete
- **Save** (bookmark button, or the menu footer) opens the dialog in `layer-only` mode. The Name is
  prefilled with the layer's display name, all selected.
  - Save calls `Store::save`: a new Yours file, atomic.
  - The combo then shows the new name (it matches by value). Toast: "Saved Night drive · in all
    profiles".
- **Rename** (Yours only): inline in the menu. It is validated as `valid_text` 1–64, then
  `Store::rename`. Layers that showed the old name as their auto name keep their text; layer names
  are profile data.
- **Delete** (Yours only): removes the file. Toast "Deleted Night drive · Undo"; Undo calls
  `Store::save` with the in-memory `Preset`, so the file name may get a `-2` suffix.
  - There is no confirm dialog, because the toast undo covers it.
  - Layers that used the preset keep their effect, because profiles hold values, not references.

### 4.4 Built-ins (data, `presets/effect/<id>.json`, author `led-setter`)
Same file shape as `ocean-wave.json`. ★ = exists today. Wave "Rainbow" and Spectrum "Spectrum" equal
`EffectSpec::default_for`, so a fresh layer shows a preset name instead of "Custom".

| Effect | id: name — colours — speed, direction |
|---|---|
| Wave (8) | `rainbow`: Rainbow — `rainbow_palette()` — 1.0, right · ★`ocean-wave`: Ocean wave — 0.8, right · `synthwave`: Synthwave — #ff2fb3 #7a2cff #00e5ff — 0.8, right · `aurora`: Aurora — #00ffa3 #00b3ff #7a5cff — 0.5, up · `wildfire`: Wildfire — #ff2a00 #ff7a00 #ffd000 — 1.6, up · `glacier`: Glacier — #ffffff #7fdbff #1e6bff — 0.6, left · `forest`: Forest — #0b6623 #3cb043 #b2ff59 — 0.7, right · `candy`: Candy — #ff6fb5 #ffd1f0 #8fd3ff — 1.2, right |
| Static (6) | ★`sunset`: Sunset gradient · `warm-white`: Warm white — #ffd8a8 · `cool-white`: Cool white — #dfe9ff · `dusk`: Dusk — #1a1446 #5b2a86 #c2185b, right · `lagoon`: Lagoon — #00c9a7 #c4fcef, down · `cyber`: Cyber — #00e5ff #ff2fb3, right |
| Breathing (4) | `calm-blue`: Calm blue — #2f6bff — 0.6 · `heartbeat`: Heartbeat — #ff1744 — 1.8 · `pastel-breath`: Pastel breath — #ffb3c7 #b3e5ff #c8f7c5 — 0.8 · `glowing-coal`: Glowing coal — #ff5a00 #ff9e00 — 0.5 |
| Spectrum (4) | `spectrum`: Spectrum — `spectrum_palette()` — 1.0 · `pastel-cycle`: Pastel cycle — #ffb3ba #ffdfba #ffffba #baffc9 #bae1ff — 0.6 · `neon-cycle`: Neon cycle — #ff00ff #00ffff #ffff00 — 1.5 · `deep-sea`: Deep sea — #0b3d91 #1e88e5 #4dd0e1 #26a69a — 0.4 |
| Ripple (4) | ★`ember-ripple`: Ember ripple · `ice-ripple`: Ice ripple — #ffffff #7fdbff #1e6bff — 1.0 · `toxic-ripple`: Toxic ripple — #ccff00 #00ff6a #003b1f — 1.4 · `plasma-ripple`: Plasma ripple — #ff2fb3 #7a2cff #00e5ff — 1.0 |
| Fade (4) | `afterglow`: Afterglow — #ffffff #ff8a3d — 1.0 · `neon-trail`: Neon trail — #00e5ff #7a2cff — 0.8 · `embers`: Embers — #ffd23f #ff3b1f — 0.6 · `frost`: Frost — #ffffff #1e6bff — 1.2 |
| Paint (1) | ★`movement-keys`, unchanged (gallery only) |

- That is 27 new files of ≈ 330–400 bytes each, ≈ 10 KiB. Built-ins total ≈ 13 KiB, so `BUILTIN_LIMIT`
  goes to `16 * 1024`. That is a constant, not a format change: no schema bump. Each file gets a
  one-line description and 1–3 tags (`animated`, `still`, `reactive`, `calm`, `warm`, `cool`, `neon`,
  `pastel`).
- Each new id is added to `FILES` in `crates/core/src/preset_builtin.rs`.

## 5. States

| State | Shot |
|---|---|
| Wave selected, 3 colours, preset matched | `lighting-v2-wave3.png`, `-wave3-light.png` |
| Wave, 16 colours, "Custom" | `lighting-v2-wave16.png`, `-900x600-wave16.png` |
| Static, 1 colour (no direction, no speed) | `lighting-v2-static.png` |
| Colour popover open (colour 2 of 3) | `lighting-v2-color.png`, `-color-light.png` |
| Preset menu open (Yours row hovered, current checked) | `lighting-v2-presets.png`, `-presets-light.png` |
| Save layer as preset | `lighting-v2-save.png` |
| Gallery, Effects tab | `lighting-v2-gallery.png`, `-gallery-light.png`, `-gallery-900x600.png` |
| Gallery, Presets tab | `lighting-v2-gallery-presets.png` |
| Layer rows: grip on every row, hovered last row (↓ disabled), grip tooltip | `lighting-v2-rows.png`, `-rows-light.png` |
| Dragging a row up (held row lifted, the row above slides down) | `lighting-v2-drag.png`, `-drag-light.png` |
| 900×600 | `lighting-v2-900x600.png` |

These states have no shot but follow the rules above:
- Empty menu group: the group is hidden.
- No Yours yet: the menu starts at Built in.
- 16 colours: no "+".
- 1 colour: the popover trash is disabled.
- Rename error: an `err` line under the row.
- 16 layers: Add disabled; the gallery tiles are disabled with "16 of 16 layers. Remove one to add
  another."

## 6. Motion
Uses the existing tokens: `dur-fast` 120, `dur` 200, `dur-slow` 280, ease-out `cubic-bezier(0.22,1,0.36,1)`.

| What | How |
|---|---|
| Colour popover open | opacity 0→1, y +4→0, 120 ms; close is instant |
| Preset menu open | inner opacity 0→1, 120 ms (`PopupWindow` itself does not animate) |
| Gallery ↔ list | as today: opacity and x 12→0, 280 ms |
| Tile and row hover | background 120 ms |
| Row actions | opacity 120 ms (`UX.md` §2.5) |
| Applying a preset | no extra motion: the canvas, thumb and strip update live |
| Toast | the existing one (slide 200 ms) |

## 7. Keyboard and accessibility

**Inspector**
- Tab order: name, Preset combo, bookmark, swatches (one tab stop with arrow-key roving), +, direction,
  sliders.
- Preset combo:
  - Enter, Space or Alt+Down opens it. In the open menu, Up and Down move, and Enter applies.
  - Esc closes the menu and returns focus to the combo.
  - F2 renames a focused Yours row, and Delete deletes it.
  - Right on "Colors from other effects" opens that list, and Left goes back.
- Swatch:
  - Enter or Space opens the colour popover, and focus goes to the hex field.
  - Esc closes the popover and returns focus to the swatch.
  - Delete, Alt+Left and Alt+Right work as today.

**Gallery**
- Tab order: Back, then the tabs (Left/Right switch), then the grid, then the footer.
- In the grid, Left/Right move by 1, Up/Down by 2, and Home/End jump to the ends.
- Enter adds the layer. Esc or Back closes the gallery.

**Accessible roles and labels**
- Combo: `combobox`, label "Preset: Synthwave".
- Menu rows: `list-item`, label "Synthwave, built in, selected".
- Swatches: `button`, label "Color 2 of 3, #7A2CFF".
- Tiles: `button`, label "Wave. Colors roll by."
- Reactive tiles add "Listens to key presses."
- The lock badge has a tooltip with the privacy line.

**Visual rules**
- Targets are at least 24×24 (WCAG 2.2 AA).
- The focus ring is 2 px `accent-fg` on every control.
- Text uses `tx-3` or stronger on `card`: ≥ 4.5:1 in both themes.
- Colour is never the only cue: "Custom" is spelled out, the current row has a check, and the
  covered-layer hint is text.

## 8. Slint 1.19 limits and how this design stays inside them
- Shadows: popover and menu (blur 16, the limit) and the held row (blur 8). Nothing else.
- No blur, scale, rotation, filter, inner shadow or dashed line is used. Hover is a fill change; focus
  is a border on an overlay rectangle.
- N-stop gradients are not data-driven: strips use `[StripStop]` segments (§3.3), and thumbnails are
  Rust images (`thumbs::draw`). The radial gradient stays only on the stage, as today.
- `PopupWindow` can't pass a click to the canvas, so the colour popover is an overlay `Rectangle`
  (§3.1). The preset menu is a `PopupWindow`.

## 9. Build plan (two developers)

**Step 0 (both, ½ day): contract.** Dev A adds the `presets-model.slint` structs, properties and
callbacks (§3.8) with stub Rust that returns empty lists. Dev B adds the `theme.slint` tokens and
`Model.color-pop-open`. Merge this before anything else.
- Check: `cargo build -p gui`, plus the existing shots test passes unchanged.

**Dev A: data and Rust.** Owns `presets/effect/*.json`, `crates/core/src/preset_builtin.rs`,
`crates/gui/src/presets.rs`, `crates/gui/src/app/{presets,layers,anim}.rs`, `crates/gui/src/thumbs.rs`
and `crates/gui/ui/presets-model.slint`.

| # | Step | Check |
|---|---|---|
| A1 | The 27 built-in files (§4.4), `FILES`, and `BUILTIN_LIMIT = 16 * 1024` | `cargo xtask presets check`; `cargo test -p core preset_builtin` (the size assert) |
| A2 | `Store::rename` with tests: same file and key, the name changes, a bad name gives an error and leaves the file unchanged, a file outside the folder is refused | `cargo test -p gui --lib presets` |
| A3 | Fill `layer-presets`, `other-color-presets` and `layer-preset-current` (match by value); refresh them on layer select, edit and store change | unit tests: a fresh Wave matches "Rainbow"; an edited colour gives -1; groups are in order |
| A4 | `apply-layer-preset` and `apply-layer-colors` with the §4.2 table, the undo toast, and removal of `fill_rainbow` | unit tests: mask, opacity, brightness and enabled are kept; the name rule both ways; colours-only keeps the speed |
| A5 | `rename-preset` and `delete-preset` with the undo toast; save from the inspector opens `layer-only` | unit test: delete then undo restores an equal `Preset` |
| A6 | Gallery data: tile thumbs at `(132,44)` / `(118,36)`, Presets-tab rows grouped by effect with Yours first, the count text "N of 16 layers" | unit test of the row order |

**Dev B: Slint.** Owns `crates/gui/ui/{theme,lighting,layers,inspector,picker,gallery,save-preset,model}.slint`,
the new `crates/gui/ui/preset-menu.slint`, and `crates/gui/tests/shots.rs`.

| # | Step | Check |
|---|---|---|
| B1 | One-card side panel, `LayersSection`, row sizes, compact switch; the dot grip, the `grip` token, grab/grabbing cursors, disabled-not-hidden ↑/↓ | shots `ux-lighting-*` and `ux-row-hover` compared with `lighting-v2-wave3.png`, `-rows.png`, `-900x600.png`; the grip is visible in the shot at rest |
| B2 | Inspector: header, Preset row (combo against the stub), colours row, strip + direction row, sliders, privacy note; picker removed except on paint | shot of Wave 3/16 and Static against the v2 shots |
| B3 | Colour popover (`picker.slint` `popover` mode, overlay in `lighting.slint`), open/close rules, eyedropper through it | shot `color`; manual: Esc returns focus to the swatch |
| B4 | `preset-menu.slint`: combo, menu, groups, rename row, colours-only sublist, footer | shot `presets` |
| B5 | Gallery 2-column tiles, lock badge, "From a preset", Presets tab rows | shots `gallery`, `gallery-900x600`, `gallery-presets` |
| B6 | `save-preset.slint` `layer-only`; new states in `shots.rs` for every row of §5; an assert that the inspector `ScrollView` viewport height ≤ its visible height in the Wave-16 states at both sizes | `cargo test -p gui --test shots` |

Order: A1, A2 and B1 start right after Step 0. A3 before B4 gets real data; until then B4 works on the
stub. A4 and A5 then plug into B4. A6 and B5 run in parallel.

**Test runs.** These runs are independent and start together, each in its own detached worktree of
the commit (`git worktree add --detach <dir> <commit>`) or with its own `--target-dir`:
1. `cargo xtask presets check`
2. `cargo test -p core`
3. `cargo test -p gui --lib`
4. `cargo test -p gui --test shots`
5. `cargo clippy --workspace -- -D warnings`

## 10. Docs to update when built
- `UX.md` §2.1: point to §3.6 here. In §2.4, the Rainbow and "no preset palettes" lines go, and the
  picker becomes the popover. §2.5: rows are 36 px.
- `PRESETS.md` §1 "Built-ins": 31 effect presets plus 2 profile presets, ≤ 16 KiB. §4.3: the Presets
  tab is grouped by effect. §4.4: the inspector opens the `layer-only` dialog.
  - Leave §4.1 to the Presets-card work.
- Move the replaced text to a history file, per the docs rule.

## 11. Open questions for the owner
1. Should layer presets be effect presets (look = effect + colours + speed + direction), with
   colours-only as a menu option? Or do you mean colour sets only? This doc assumes the first.
2. Can the built-in budget go from 8 KiB to 16 KiB, for 31 built-in effect presets?
3. When a preset is applied, should the layer take the preset's name, unless you renamed the layer?
4. Are the built-in names and palettes in §4.4 OK, or do you want to swap or add some?
5. Gallery: can the group headers go, with a lock badge marking the reactive tiles?
6. The colour popover covers the right third of the board while open. Is that OK, or do you want it
   anchored below the swatches, which pushes the sliders down?
