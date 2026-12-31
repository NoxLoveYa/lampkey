# Space bar lights as slots

The reference for the lights under the space bar of 60 / 80 % boards: four (two each side of the switch) or five,
see section 3. Owner ask (2026-12-20): show them in the editor and in the effects, so a wave crosses the bar instead
of stopping on one colour. Built in core, provider, effects, daemon, the preset tools and the GUI.

## 1. Decision

Each light under the space bar is its own layout key (a **slot**) with id `Space.n`, `n` from 1 to 5 left to right.
Matrix cell `(5, 3 + n)`, rect an equal part of the bar. A board lists only the lights it has: a bar of four is
`Space.1`, `Space.2`, `Space.4`, `Space.5`, without `Space.3` (the switch's own cell, `(5, 6)`). Frames, effects,
paint, brush, select and eyedropper are per slot, so they work by construction. `Space` stays the physical key: what
Raw Input reports, what switch overrides use, what the layout check asks for. One core rule links the two:

- **Lookup:** a per-key map (paint colours, mask, switch override) is read for slot `Space.n` as `Space.n`, else
  `Space`. For a `Space` slot (a board with one LED there) it is read as `Space`, else from the `Space.n` entries
  that exist: a colour is their average (per channel, in the frame's colour space), a mask covers the bar when any
  segment is covered. Owner decision, 2026-12-20.

So an old profile that paints `Space` lights every light the same, and a profile painted per segment on a 60HE shows
the average of its segments on a Wooting Two: the whole bar is one colour there. A file that names `Space.3` loads on
a bar of four, which ignores it. No file migration.

## 2. Model (crate `core`)

```rust
// key.rs
pub enum KeyId { /* named keys */, Grid(u16),
    /// Light `n` (1..=SPACE_LEDS, left to right) under a space bar that has several. Text `Space.3`.
    SpaceLed(u8) }
pub const SPACE_LEDS: u8 = 5; // the highest `n`, not the number of lights of a board
impl KeyId {
    /// The physical key: `Space` for `SpaceLed(_)`, else itself.
    pub fn base(self) -> KeyId;
    /// Where a slot reads a per-key map that has no entry for it: `SpaceLed(_)` -> `Space`, else `None`.
    pub fn fallback(self) -> Option<KeyId>;
}
/// `map[slot]`, else `map[slot.fallback()]`. For maps written on `Space`: paint colours use
/// `color::lookup_color` (average of the segments), masks `in_set`.
pub fn lookup<V>(map: &BTreeMap<KeyId, V>, slot: KeyId) -> Option<&V>;
pub fn in_set(set: &BTreeSet<KeyId>, slot: KeyId) -> bool;   // same rule for masks
```

- Parse: `Space.` plus exactly one digit `1..=5`; `Space.0`, `Space.6`, `Space.01`, `Space.` fail. Display and serde
  use the same text, so it works as a JSON map key.

`layout.rs`:

- `slots(&self, key) -> impl Iterator<Item = usize>`: the slot of `key`, or every slot whose `base()` is `key`
  (`Space` on a 60HE gives 4). `index_of` stays exact.
- `space_lights(&self)`: the board's `Space.n`, left to right. Code that needs the number of lights asks this.
- `covers(&self, key) -> bool`: `key` has a slot, or `key.fallback()` has one. "This board shows it."
- `validate`: `LayoutError::WholeAndSegments(KeyId)` when a layout has both `Space` and a `Space.n`.

`color.rs` `Frame`: `set(layout, key, c)` sets every slot of `key`; `get` reads the first; `paint` reads each slot
through `lookup`.

## 3. Lights per model

Listed in one place: `SPACE_BAR_LEDS` in `crates/provider-wooting/layouts/generate.py`. Rects split the bar into
equal parts; the effects sample their centres.

| Boards | Lights | Space rect `[x, y, w, h]` | Slot x (w) | Cells, left to right |
|---|---|---|---|---|
| 60HE, 60HE (ARM), 60HE+: ANSI, ISO | 4 | `[3.75, 4, 6.25, 1]` | 3.75, 5.3125, 6.875, 8.4375 (1.5625) | (5,4) (5,5) (5,7) (5,8) |
| 80HE ANSI, ISO | 4 | `[3.75, 5.25, 6.25, 1]` | same x, y 5.25 | same |
| 60HE V2: ANSI, ISO | 5, unconfirmed | `[3.75, 4, 6.25, 1]` | 3.75, 5.0, 6.25, 7.5, 8.75 (1.25) | (5,4) to (5,8) |
| 80HE JIS | 5, unconfirmed | `[4.5, 5.25, 4.5, 1]` | 4.5, 5.4, 6.3, 7.2, 8.1 (0.9) | (5,4) to (5,8) |
| 60HE V2 split (ANSI, ISO) | none | unchanged: `SpaceLeft` (5,5), `Vendor1` (5,6), `SpaceRight` (5,7) | | split of the lights undocumented |
| One, Two, Two LE, Two HE, Two HE (ARM) | none | unchanged `Space` (5,6) | | SDK picture: no LED besides the switch |
| UwU, UwU RGB | none | no space bar | | |

Evidence:

- **60HE+ ANSI:** confirmed on the board (owner, 2026-12-22). `space-order` lit red, orange, green, blue from left to
  right and no yellow: cells (5,4) (5,5) (5,7) (5,8) in that order, and no light at (5,6), the middle.
- **60HE+ ISO, 60HE, 60HE (ARM), 80HE ANSI and ISO:** not checked on a board. The OpenRGB
  [LED map](https://gitlab.com/CalcProgrammer1/OpenRGB/-/blob/master/Controllers/WootingKeyboardController/RGBController_WootingKeyboard.cpp)
  has two space bar LEDs on each side of the Space key's cell, and the
  [80HE FAQ](https://wooting.io/wooting-80he) states "4 additional LEDs (2 on each side of the spacebar) similar to
  the 60HE".
- **60HE V2:** no source states a count. **80HE JIS:** the 80HE FAQ states 2 lights (one each side) but no source
  gives their cells. Both stay at five until a board is checked (section 7).

- The slot at the middle, or right of it, carries the label `"Space"`; the others `""` (one legend on the cap).
- No other key in any layout file owns extra cells. Nothing else splits.
- Slots sit where `Space` was in key order, so frames keep the bottom row in reading order.

## 4. Effects and input

- Sampling (`KeyGrid::from_layout`): each slot has its own centre, so wave, spectrum and gradient give each light
  its own colour.
- Paint and the compositor mask read a slot with `key::lookup` and `key::in_set`.
- A key-press effect lights every slot that shares the pressed key's base. A Space press lights every light (fade).
  Ripple starts one ring per press, from the middle of the bar's lights (`crates/effects/src/builtin/ripple.rs`).
- A scene draws at the middle of the bar; the brighter of the lights nearest it is copied to the rest
  (`crates/effects/src/scene/guard/bar.rs`).
- Raw Input stays `Space`. `Preview.keys_down` stays physical keys.
- Switch correction reads each slot through `key::lookup`. Overrides are stored on `Space` (the switch is one key);
  `devices.json` does not change.

## 5. Editor and other drawings

- **Canvas:** a space bar is one cap with all its lights (`crates/gui/src/draw/caps.rs`).
- **Hover, brush, select, marquee, arrows:** per slot: `geometry::key_at`, `keys_in_box`, `keys_on_segment`,
  `neighbor` (`crates/gui/src/geometry.rs`). Selected or hovered, the bar has one ring; the brush and the key cursor
  ring the one light they act on. Fill all paints every light.
- **Names:** "Space bar, part 2 of 4" counts the lights the board has (`crates/gui/src/draw/names.rs`).
- **Erasing:** erasing one light of a bar painted as `Space` first writes `Space` on the other lights
  (`crates/gui/src/app/paint/tools.rs`).
- **One form of the bar:** every paint write goes through `key::merge_paint(held, new, lights)`, with the
  `space_lights` of the board painted on: writing `Space` drops the held `Space.n`; writing every light of the bar
  (or all five ids) drops the held `Space` and `Space.n`. So a bar painted on a Two and then on a 60HE (or the
  reverse) shows the last paint on both, and a layer never holds both forms of a whole bar.
- **Painted:** the hover and the brush say "painted" by `color::lookup_color` (what the board shows), so `Space.1`
  alone counts as painted on a one-LED bar. `key::lookup` is for maps written on `Space` only (switch overrides).
- **Check and switch dialogs** (`crates/gui/src/app/check.rs`, `crates/gui/src/app/switches.rs`) are about physical
  keys: they draw `geometry::whole_keys(&layout)` (segments merged back into one `Space` cap, union rect, label
  "Space"). The check rings the whole bar; a switch override lands on `Space`.

## 6. Compatibility

| Area | Rule |
|---|---|
| Old profiles (`"Space": "#…"`, mask `["Space"]`) | Load as they are; every light reads `Space`. No migration. |
| Files naming `Space.3` | Load on a bar of four, which shows nothing for it. |
| Profile schema | `PROFILE_SCHEMA_SPACE = 3` (`PROFILE_SCHEMA` is 4 since scenes, `ARCHITECTURE.md`, "Scenes"). A file is written as **3 only when** a paint key or mask names a `Space.n`, else 2, so older builds keep reading it. Reading accepts 1 (migrated), 2, 3. An older build skips a schema-3 file (never renamed `.bad`), as the schema rule says; without the bump it would fail to parse `Space.1` and quarantine the file. |
| Presets, same name (`docs/PRESETS.md` §5) | A used key counts as present when `target.covers(key)`. `Space` onto a 60HE and `Space.n` onto a Two need no mapping window. The target slots that show it (every light for `Space`, the one `Space` for `Space.n`) are marked taken. |
| Presets, fill new keys (step 4) | A target key whose `fallback()` is a used source key is not new (`Space.n` from `Space`, `Space` from any `Space.n`). A light the source bar lacks is new (`Space.3` from a bar of four): it takes a neighbouring light's colour, the left one on a tie. |
| Presets onto a split bar | A target that has neither `Space` nor `Space.n` (60HE V2 split) sees the used `Space.n` as one `Space` (`resolve` folds them before the plan), so the existing path applies: no window, `SpaceLeft` / `SpaceRight` ← `Space`. `apply_map` reads a `Space` source through `lookup_color` / `in_set`: the halves take the average of the painted segments. |
| Presets, split onto slots | Each half is suggested onto a light under it, and the other lights take the half that covers them (a light under no half takes the nearest, the left one on a tie). No slot stays dark. |
| Mapping window | The source picture of a 60 / 80 % board has no `Space` key: a missing `Space` is marked over the union rect of its segments (`geometry::whole_keys`), and a click on a segment selects the `Space` the preset uses (the base when the base is missing or used and the segment is not). |
| `xtask presets check` | "Every key exists in the layout" uses `covers`. The built-in `wasd-focus` (80HE, `Space`) keeps passing. |
| Preset index | `frame` follows the key order; `index-bot` regenerates on a layout JSON change. A build whose layout has another slot count shows no thumbnail for that entry (frame does not fit). |
| Switch overrides | Stored on `Space`; apply to every light through `lookup`. |
| IPC | A frame has one colour per slot of the layout the daemon sends with it. |
| Layout check (`crates/daemon/src/engine/devices.rs`) | "Has key" is `slots(key).next().is_some()`; `lit_key_frame` lights all slots of `Space` through `Frame::set`. The `Space`-before-halves rule stays. |
| Site and wasm (`effects-wasm`, `site/js`) | The site loads the same layout JSON: `Preview::press` on a segment sends `Space.n` and `KeyLight` lights the whole bar. `player.js` maps the keyboard's `Space` to the first slot and sinks the bar's caps together. The bar is one cap with no legend: the 2D board joins each slot to the next one the layout has and colours each, so a wave crosses it. The WebGL board paints the whole cap in the average of its slots. `site/js/engine.check.mjs` checks the joins on every split layout, `site/js/check/presets.mjs` presses Space on `wooting/60he-ansi`. |
| Provider | `buffer.rs` writes one cell per key. |

## 7. Risks and open questions

- **Unchecked boards:** only the 60HE+ ANSI is confirmed. On another board, run the check of section 8.
- **Light spacing** is assumed even under the cap; the real x positions are not in any source. Only the look of a
  wave depends on it.
- **Ripple from Space:** one ring per press (owner decision, 2026-12-31). It was one per light: four or five rings
  crossed and made keys flash more often than WCAG 2.3.1 allows.
- **Full-size boards** show the average of the painted segments when a profile paints segments only (owner decision,
  2026-12-20).
- **Split space bar** (60HE V2 split) likely has lights under both halves too; mapping unknown without a board, so it
  stays one cell per key.

## 8. Checking a board

Needs the board, not while gaming.

```
cargo run -p provider-wooting --example wooting_hw -- space-order
```

It writes the layout's `Space.n` in their colours (1 red, 2 orange, 3 yellow, 4 green, 5 blue; everything else black)
on the first Wooting board and holds it 5 s, printing the cell of each. **Expected** from left to right under the
space bar: red, orange, green, blue on a bar of four; red, orange, yellow, green, blue on a bar of five. A colour
that does not show has no light in that cell; a wrong order means wrong cells. Either way edit `SPACE_BAR_LEDS` in
`crates/provider-wooting/layouts/generate.py`, run `python generate.py` and `cargo test --workspace`. On a board whose
layout has no lights there (full-size, TKL, One, Two, split bar) the command stops with an error and writes nothing.
