# Space bar LEDs as five slots

The reference for the 5 LEDs under the space bar of 60 / 80 % boards. Owner ask (2026-12-20): show them in the
editor and in the effects, so a wave crosses the bar instead of stopping on one colour. Built in core,
provider, effects, daemon, the preset tools and the GUI (section 7). Shots: `cargo test -p gui --test space_bar`
writes `crates/gui/target-shots/space-bar-*.png`.
Mockup: `mockup/space-leds.html`, render `mockup/shots/space-leds.png` (today vs proposed, editor row at 2x).

## 1. Decision

Each LED under the space bar becomes its own layout key (a **slot**) with id `Space.1` to `Space.5`,
left to right, a rect one fifth of the bar and one matrix cell. Frames, effects, paint, brush, select
and eyedropper are already per slot, so they work by construction. `Space` stays the physical key: what
Raw Input reports, what switch overrides use, what the layout check asks for. One core rule links the
two:

- **Lookup:** a per-key map (paint colours, mask, switch override) is read for slot `Space.n` as
  `Space.n`, else `Space`. For a `Space` slot (a board with one LED there) it is read as `Space`, else
  from the `Space.1..5` entries that exist: a colour is their average (per channel, in the frame's
  colour space), a mask covers the bar when any segment is covered. Owner decision, 2026-12-20.

So an old profile that paints `Space` lights all 5 LEDs the same, and a profile painted per segment on
a 60HE shows the average of its segments on a Wooting Two: the whole bar is one colour there. No file migration.

`KeyDef.extra_leds` goes away: after this change no layout uses it.

## 2. Model (crate `core`)

```rust
// key.rs
pub enum KeyId { /* named keys */, Grid(u16),
    /// LED `n` (1..=SPACE_LEDS, left to right) under a space bar that has several. Text `Space.3`.
    SpaceLed(u8) }
pub const SPACE_LEDS: u8 = 5;
impl KeyId {
    /// The physical key: `Space` for `SpaceLed(_)`, else itself.
    pub fn base(self) -> KeyId;
    /// Where a slot reads a per-key map that has no entry for it: `SpaceLed(_)` -> `Space`,
    /// `Space` -> `SpaceLed(3)`, else `None`.
    pub fn fallback(self) -> Option<KeyId>;
}
/// `map[slot]`, else `map[slot.fallback()]`. For `Space` the fallback is only the centre slot: paint
/// colours use `color::lookup_color` (average of the segments), masks `in_set`.
pub fn lookup<V>(map: &BTreeMap<KeyId, V>, slot: KeyId) -> Option<&V>;
pub fn in_set(set: &BTreeSet<KeyId>, slot: KeyId) -> bool;   // same rule for masks
```

- Parse: `Space.` plus exactly one digit `1..=5`; `Space.0`, `Space.6`, `Space.01`, `Space.` fail.
  Display and serde use the same text, so it works as a JSON map key.
- shortcut: centre = `SpaceLed(3)` assumes 5 LEDs, true for every Wooting board with them; a board with
  another count needs `SPACE_LEDS` per layout.

`layout.rs`:

- Drop `extra_leds` and `cells()`; one key, one cell again.
- `slots(&self, key) -> impl Iterator<Item = usize>`: the slot of `key`, or every slot whose `base()`
  is `key` (`Space` on a 60HE gives 5). `index_of` stays exact.
- `covers(&self, key) -> bool`: `key` has a slot, or `key.fallback()` has one. "This board shows it."
- `validate`: new `LayoutError::WholeAndSegments(KeyId)` when a layout has both `Space` and a
  `Space.n`.

`color.rs` `Frame`: `set(layout, key, c)` sets every slot of `key`; `get` reads the first; `paint`
reads each slot through `lookup`.

## 3. LED positions per model

Cells from `layouts/generate.py` (`SPACE_BAR_LEDS`, OpenRGB maps; confirmed lit as one bar on the
owner's 60HE+ ANSI, order not yet confirmed). Rects split the bar into 5 equal parts; the effects sample
their centres.

| Boards | Space rect `[x, y, w, h]` | Slots `Space.1..5`: x (w) | Cells, left to right |
|---|---|---|---|
| 60HE, 60HE (ARM), 60HE+, 60HE V2: ANSI, ISO | `[3.75, 4, 6.25, 1]` | 3.75, 5.0, 6.25, 7.5, 8.75 (1.25) | (5,4) (5,5) (5,6) (5,7) (5,8) |
| 80HE ANSI, ISO | `[3.75, 5.5, 6.25, 1]` | same x, y 5.5 | same |
| 80HE JIS | `[4.75, 5.5, 4.75, 1]` | 4.75, 5.7, 6.65, 7.6, 8.55 (0.95) | same |
| 60HE V2 split (ANSI, ISO) | unchanged: `SpaceLeft` (5,5), `Vendor1` (5,6), `SpaceRight` (5,7) | none | split of the 5 LEDs undocumented |
| One, Two, Two LE, Two HE, Two HE (ARM) | unchanged `Space` (5,6) | none | SDK picture: no LED besides the switch |
| UwU, UwU RGB | no space bar | | |

- Labels: `Space.3` carries `"Space"`, the others `""` (one legend on the cap).
- No other key in any layout file owns extra cells (`generate.py` lists none). Nothing else splits.
- Slots sit where `Space` was in key order, so frames keep the bottom row in reading order.

## 4. Effects and input

- Sampling (`KeyGrid::from_layout`) is unchanged: each slot has its own centre, so wave, spectrum and
  gradient give 5 colours across the bar.
- `effects/builtin/paint.rs` and the compositor mask use `lookup` / `in_set`.
- `key_light.rs` `KeyLight::apply`: an event lights **every** slot with `slot.base() == ev.key.base()`,
  calling `on_down` for each. A Space press lights all 5 (fade), and ripple starts one ring per LED: the
  rings merge (`max`) into one band leaving the bar. 5 of `MAX_RINGS = 64` per press.
- Raw Input stays `Space`. `Preview.keys_down` stays physical keys.
- `switches/setting.rs` `Correction::new`: per slot, `lookup(&keys, slot)`. Overrides are stored on
  `Space` (the switch is one key); `devices.json` does not change.

## 5. Editor and other drawings

- **Canvas** (`keyboard.slint`, `types.slint` `KeyCap`): two new fields `join-left`, `join-right`
  (set in `lighting.rs` `cap()` for `Space.2..5` / `Space.1..4`). A joined side uses an inset of 0.5 px
  instead of `cap-gap` and square corners (`border-top-left-radius` etc., Slint 1.19), on the face and
  the skirt. Result: one cap with 1 px plate-coloured dividers.
- **Press:** `refresh_keys` sets `down` when `s.down` holds `key.id.base()`: the 5 segments sink
  together.
- **Hover** (`describe_key`): `SpaceLed(n)` shows "Space n"; colour and hex of that segment; "painted"
  through `lookup`.
- **Brush, select, marquee, eyedropper, arrows:** per slot already (`geometry::key_at`,
  `keys_on_segment`, `keys_in_box`, `neighbor`). Selection ring and focus ring are per segment. Fill all
  paints all 5.
- **Painting over an old `Space` entry:** painting `Space.2` adds that key; the others keep reading
  `Space`. No per-key erase exists today; if one is added it must first replace `Space` by its 5
  segments, or the erased segment falls back to `Space`.
- **One form of the bar:** every paint write (`Draft::paint` in the GUI, `SetKeyColors` in the daemon) goes
  through `key::merge_paint(held, new)`: writing `Space` drops the held `Space.1..5`; writing all five
  `Space.n` drops the held `Space`. So a bar painted on a Two and then on a 60HE (or the reverse) shows the
  last paint on both, and a layer counts the bar once (`Space`) or five times (`Space.1..5`), never six.
- **Painted:** the hover and the brush say "painted" by `color::lookup_color` (what the board shows), so
  `Space.1` alone counts as painted on a one-LED bar. `key::lookup` (with `fallback`: `Space` reads
  `Space.3`) is for maps written on `Space` only (switch overrides).
- **Layout check dialog** (`app/check.rs`) and **switch per-key dialog** (`app/switches.rs`) are about
  physical keys: they draw `geometry::whole_keys(&layout)` (segments merged back into one `Space` cap,
  union rect, label "Space"). The check rings the whole bar; a switch override lands on `Space`.
- **Thumbnails** (`thumbs.rs`: `draw`, `draw_keys`), presets list, mapping window, profiles: they draw slots
  with the same joined sides as the canvas (`geometry::joins`), so the bar is one cap with the wave across it.
- **Empty state** sample (`sample.rs`): unchanged, one Space cap.

## 6. Compatibility

| Area | Rule |
|---|---|
| Old profiles (`"Space": "#…"`, mask `["Space"]`) | Load as they are; all 5 slots read `Space`. No migration. |
| Profile schema | `PROFILE_SCHEMA_SPACE = 3` (`PROFILE_SCHEMA` is 4 since scenes, `ARCHITECTURE.md`, "Scenes"). A file is written as **3 only when** a paint key or mask names a `Space.n`, else 2, so older builds keep reading it. Reading accepts 1 (migrated), 2, 3. An older build skips a schema-3 file (never renamed `.bad`), as the schema rule says; without the bump it would fail to parse `Space.1` and quarantine the file. |
| Presets, same name (`preset_map.rs` §5.2 step 1) | A used key counts as present when `target.covers(key)`. `Space` onto a 60HE and `Space.1..5` onto a Two need no mapping window. The target slot that serves it (`Space` or `Space.3`) is marked taken. |
| Presets, fill new keys (step 4) | A target key whose `fallback()` is a used source key is not new (`Space.1..5` from `Space`, `Space` from any `Space.n`). |
| Presets onto a split bar | A target that has neither `Space` nor `Space.n` (60HE V2 split) sees the used `Space.1..5` as one `Space` (`resolve` folds them before the plan), so the existing path applies: no window, `SpaceLeft` / `SpaceRight` ← `Space`. `apply_map` reads a `Space` source through `lookup_color` / `in_set`: the halves take the average of the painted segments. |
| Presets, split onto 5 slots | A `Space.n` slot under no used half (the middle one, over `Vendor1`) takes the nearest used `SpaceLeft` / `SpaceRight` by centre distance, the left one on a tie. No slot stays dark. |
| Mapping window | The source picture of a 60 / 80 % board has no `Space` key: a missing `Space` is marked over the union rect of its segments (`geometry::whole_keys`), and a click on a segment selects the `Space` the preset uses (`Fit::select`: the base when the base is missing or used and the segment is not). |
| `xtask presets check` | "Every key exists in the layout" uses `covers`. The built-in `wasd-focus` (80HE, `Space`) keeps passing. |
| Preset index | `frame` follows the new key order; `index-bot` regenerates on the layout JSON change. Older builds show no thumbnail for 60 / 80 % entries (frame does not fit) and leave out entries whose `keys` name `Space.n` (current rule). |
| Switch overrides | Stored on `Space`; apply to all 5 slots through `lookup`. |
| IPC | `PROTOCOL = 8`: frames of 60 / 80 % boards grow by 4 and messages carry the new key text. A mismatched GUI is told to restart (existing handshake). |
| Layout check (`engine/layout_check.rs`, `devices.rs`) | "Has key" is `slots(key).next().is_some()`; `lit_key_frame` lights all slots of `Space` through `Frame::set`. The `Space`-before-halves rule stays. |
| Site and wasm (`effects-wasm`, `site/js`) | The site loads the same layout JSON: segments appear and waves cross the bar. `Preview::press` on a segment sends `Space.n`; `KeyLight` lights the whole bar. `player.js` maps the keyboard's `Space` to the first slot (`Space.1..5` only, no `Space` key) and sinks the five caps together; `board-2d.js` and `board-gl.js` draw the slots joined (no inner gap, square inner corners; `space-bar.js` is the shared rule). `site/js/site.check.mjs` presses Space on `wooting/60he-ansi`. |
| Provider | `buffer.rs` writes one cell per key again. |

## 7. Build plan

Every step's checks start together, not one after another (separate worktrees where the queue runs one
job per checkout). Step 1 first; then 2, 3 and 5 in parallel; 4 after 2; 6 after 1 to 3.

| # | Brief | Files | Check |
|---|---|---|---|
| 1 | Core model | `core/src/key.rs` (`SpaceLed`, `base`, `fallback`, `lookup`, `in_set`), `layout.rs` (drop `extra_leds`; `slots`, `covers`, `WholeAndSegments`), `color.rs` (`Frame` set/get/paint), `profile_file.rs` (schema 3 rule), `ipc.rs` (protocol 8), `switches/setting.rs` (`Correction` by slot); remove `extra_leds: Vec::new()` from the 12 test and sample `KeyDef`s | `cargo test -p led-core`: `Space.n` text roundtrips and bad spellings fail; `lookup` both ways; an old file with `"Space"` paints 5 equal slots (`Frame::paint`); a profile with `Space.2` saves as schema 3, one without as 2; a schema-3 file reads; `Correction` with a `Space` override scales all 5 slots; `protocol_is_8` |
| 2 | Layouts and provider | `layouts/generate.py` (5 slots instead of `extra`), regenerated `layouts/wooting/*.json`, `src/models.rs` test (slots and cells per table §3), `src/buffer.rs` (one cell per key), `examples/hw.rs` (`space-real` becomes `space-order`: `Space.1..5` red, orange, yellow, green, blue, held 5 s), `README.md` | `cargo test -p provider-wooting`; wave tests in `src/buffer.rs` (dev-dependency `effects`; `buffer` stays private): a wave on `wooting/60he-plus-ansi` gives 5 different colours at buffer cells (5,4)..(5,8), in hue order left to right; `python generate.py` twice gives no diff |
| 3 | Effects and wasm | `effects/src/builtin/paint.rs`, `compositor.rs` (mask), `key_light.rs` (all slots of the base); `effects-wasm` test | `cargo test -p effects`: a `Space` press on a segmented grid lights 5 slots and starts 5 rings; a paint `{Space: red}` fills 5 slots; `cargo test -p effects-wasm`: press on slot `Space.4` lights all 5 |
| 4 | Daemon | `engine/layout_check.rs` (presence by `slots`), `engine/devices.rs`, `examples/ipc_smoke.rs`, engine tests with a segmented fake layout | `cargo test -p daemon`: the check lights 5 cells for `Space` and still tells split from whole; an old profile renders 5 equal; a Raw Input `Space` press through the scene lights 5 slots |
| 5 | Preset mapping and CI check | `core/src/preset_map.rs` (steps 1 and 4 by `covers` / `fallback`), `xtask/src/presets_task/check.rs` | `cargo test -p led-core preset`: `wasd-focus` (80HE, `Space`) onto 60HE+ has nothing unmapped; a 60HE preset with `Space.1..5` onto `two-he-iso` opens no window and `Space` shows the average of `Space.1..5`; `cargo xtask presets check` passes |
| 6 | GUI | `ui/types.slint` (`KeyCap.join-left/right`), `ui/keyboard.slint` (joined caps), `src/app/lighting.rs` (`cap`, `refresh_keys` down by base, `describe_key`), `src/geometry.rs` (`whole_keys`), `src/app/check.rs`, `src/app/switches.rs`, shot tests | `cargo test -p gui`: hover over `Space.3` shows "Space 3"; brush across the bar paints 5 slots; eyedropper on `Space.5` picks its colour; held `Space` sets `down` on 5 caps; check dialog has one lit `Space` cap; switch override on the bar is stored as `Space`. Headless shots of Lighting with a wave on a 60HE: the bar shows 5 colours and one legend |
| 7 | Docs | `ARCHITECTURE.md` §3 IPC (protocol 8), §5 key model (slots, `lookup`), §6 detection step 4, §7 profile schema 3 rule; `PRESETS.md` §5.2 (`covers`); `SWITCHES.md` §7 (overrides on `Space` apply to all slots); this file becomes the reference, "Design, not built yet" removed | review |

## 8. Risks and open questions

- **LED order** left to right is assumed from the cell numbers (col 4 leftmost); see the owner check.
- **LED spacing** is assumed even under the cap; the real LED x positions are not in any source. Only
  the look of a wave depends on it.
- **Ripple from Space:** one ring per LED (owner decision, 2026-12-20).
- **Full-size boards** show the average of the painted segments when a profile paints segments only
  (owner decision, 2026-12-20).
- **Split space bar** (60HE V2 split) likely has LEDs under both halves too; mapping unknown without a
  board, so it stays one cell per key.
- **Split to whole bar (built):** a preset mapped from a 60HE V2 split layout onto a 5-slot bar suggests `SpaceLeft` to `Space.2` and `SpaceRight` to `Space.5` (the slot under each half's centre) and fills the free slots from the half whose rect covers them (the middle slot, under no half, takes the nearest half, the left one on a tie), so nothing is left unmapped or dark. Before this change it suggested one half onto `Space` and left the other to the user.
- **Merge risk:** `types.slint` and `src/app/lighting.rs` are near the parallel Lighting panel rebuild;
  this change touches only the `KeyCap` struct, `cap()`, `refresh_keys` and `describe_key`.

## 9. Owner check on the board

Needs the board, not while gaming. Nothing here was run without hardware; the layouts assume the cell order.

```
cargo run -p provider-wooting --example hw -- space-order
```

It writes `Space.1..5` red, orange, yellow, green, blue (everything else black) on the first Wooting board
and holds it 5 s, printing the cell of each. **Expected:** from left to right under the space bar:
red, orange, yellow, green, blue. If the order is reversed (or any LED is out of place), swap the cells in
`SPACE_BAR_LEDS` in `crates/provider-wooting/layouts/generate.py`, run `python generate.py` and
`cargo test -p provider-wooting`; nothing else changes. On a board whose layout has no 5 slots (full-size,
TKL, One, Two, split bar) the command stops with an error and writes nothing.
