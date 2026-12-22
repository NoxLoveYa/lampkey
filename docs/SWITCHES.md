# Switches and colour correction

Some switch housings tint the LED light. Gateron magnetic switches with a turquoise bottom
housing absorb red, so white comes out cyan. led-setter corrects this on the keyboard only.
The preview, the editor and every colour in the GUI stay as authored.

## 1. Decisions

| Topic | Decision |
|---|---|
| Model | Three per-channel gains (white balance), normalised so the largest gain is 1.0. |
| Where | Daemon output stage, fused with brightness, before dither and the RGB565 write. |
| Scope | Per board, in `devices.json` (schema 2). Per-key correction is in v1 (§7). |
| Detection | Not possible (§2). The user picks a switch from a list, or calibrates by eye. |
| Calibration | 3×3 grid of candidate whites on the keyboard, step halves each round, 3 rounds, then optionally a colour wheel and sliders. |
| Data | `switches/<maker>/<slug>.json` hold calibrations; CI derives gains and status into `switches/index.json`; the GUI embeds the index and fetches a newer one. |
| Licence | CC0, as `presets/`. |

## 2. Detection: not possible

- **RGB SDK** v1.8.0 `WOOTING_USB_META`: `connected, model, max_rows, max_columns,
  led_index_max, device_type, v2_interface, layout, uses_small_packets, uses_multi_report`.
  No switch field. [wooting-usb.h](https://raw.githubusercontent.com/WootingKb/wooting-rgb-sdk/v1.8.0/src/wooting-usb.h)
- **Analog SDK** `WootingAnalog_DeviceInfo_FFI`: vendor/product id, names, device id, type,
  support level. No switch field. [wooting-analog-sdk.h](https://raw.githubusercontent.com/WootingKb/wooting-analog-sdk/develop/includes/wooting-analog-sdk.h)
- **Wootility 5.3.0** (13 Apr 2026, firmware 2.13.0) added a Switch Selector: the user enters
  which of 28 switch types is installed, for analog calibration. No public API reads it back.
  The SDK's raw `wooting_usb_send_feature_with_response` could reach the firmware, but the
  command set is undocumented; we do not reverse-engineer it.
  [blog](https://wooting.io/post/wootility-v5-3-0-is-live), [changelog](https://wooting.io/wootility/changelogs/5.3.0)
- No board has a light sensor; analog travel says nothing about housing colour.

Entries carry a `wootility` name, so reading the Selector later (if Wooting documents it) is
a data lookup.

## 3. Correction model

| Option | Per-frame cost (110 keys) | Measurable by eye? | Verdict |
|---|---|---|---|
| **3 gains** | 330 f32 multiplies, the brightness loop today | Yes: 2 free axes | **Chosen** |
| 3×3 matrix | 990 multiplies + 660 adds | No: 8 free values need an instrument | Optional |
| Gains + gamma | 330 `powf`, ~10× slower | No: needs grey steps and a meter | Rejected |

Why gains suffice: a tinted housing transmits a fixed fraction of each LED primary. The
primaries are narrow, so cross-talk is small and the transfer is diagonal. If the firmware
applies a gamma γ, a code gain `g` becomes `g^γ` in light: still one constant per channel,
which calibrating code values by eye measures directly.

### 3.1 Gains

- `gains: [r, g, b]`, each in `0.25..=1.0`, `max == 1.0` (± 0.001). Output is never above the
  input, so nothing clips. Trade: pure green and blue get dimmer by their gain.
- Rejected: correcting only near-white colours (non-linear, pastels drift).
- Calibration axes in log2 units, `u` warm/cool and `v` green/magenta:

```
raw = (2^u, 2^-v, 2^-u);  gains = raw / max(raw), clamped to >= 0.25
u = log2(r / b) / 2;  v = -log2(g / sqrt(r * b))     // inverse, ignores normalisation
```

A cyan cast needs `u ≈ v ≈ +0.3`: gains `(1.0, 0.66, 0.66)`.

### 3.2 Placement

`send_scene` (`crates/daemon/src/engine/render.rs`) today: `scene.raw.clone()` →
`scale_brightness(frame, f)` → compare with `live.frame` → `send_frame`. Change:

- New `core::switches::Correction::apply(&self, frame: &mut [Rgb], brightness: f32)` replaces
  `scale_brightness`; per channel `factor = f × gains`, cached per board. Same loop and rounding, in place, no
  new allocation. `k == [1.0; 3]` skips the loop.
- `live.frame` stores the corrected frame, so the change check still works.
- The preview reads `scene.raw` and the GUI draft: neither sees gains.
- Dither (`motion-output`, provider `write_frame`) and the SDK's RGB565 truncation run after.

**RGB565:** 32/64/32 levels. Gain 0.66 on blue leaves ~21 of 32, and dim values can drop to 0
(blue 8 × 0.66 = 5 → 0 after `>> 3`). At ≥ 40 fps the dither carries the remainder; still
scenes round to nearest. Accepted: boosting channels above 1.0 instead would clip whites.

## 4. Switch list

### 4.1 Files

`switches/README.md` (how to calibrate and share), `switches/index.json` (CI only), and one
`switches/<maker>/<slug>.json` per switch:

```json
{
  "schema": 1, "id": "gateron/magnetic-jade", "name": "Magnetic Jade", "maker": "Gateron",
  "housing": "PC top, nylon bottom (turquoise)", "wootility": "Gateron Jade",
  "calibrations": [
    { "author": "NoxLoveYa", "gains": [1.0, 0.78, 0.76], "how": "eye-3x3",
      "board": "wooting/60he-ansi", "date": "2026-12-21" }
  ]
}
```

- `id` = `<maker>/<slug>`, both `[a-z0-9-]{1,48}`, equal to the path. `how`: `eye-3x3`,
  `eye-manual` or `meter` (with `instrument`). Name and housing ≤ 64 chars, ≤ 32
  calibrations, file ≤ 8 KiB.
- `index.json`: `{ schema, generated, commit, switches: [{ id, name, maker, housing,
  wootility, gains, status, n }] }`. CI sets `gains` = per-channel median, renormalised
  (a `meter` reading counts as three calibrations by eye), and:
  - `unmeasured`: no calibration, `gains` null.
  - `unverified`: one calibration, or several that disagree.
  - `verified`: one `meter`, or ≥ 2 authors whose gains agree within 0.08 per channel.
- Unmeasured switches are listed so users can say what they have and are invited to
  calibrate. The first file is the owner's Gateron magnetic switch with `calibrations: []`,
  filled by their calibration. Others start from Wootility's list (Lekker v1/v2, Tikken,
  Gateron Jade family, KS-20, TTC KOM, Geon), all unmeasured. No guessed gains ship.

### 4.2 Hosting (as PRESETS §3)

- **Embedded:** `include_str!` of `switches/index.json` at build time.
- **Online:** `https://raw.githubusercontent.com/NoxLoveYa/led-setter/main/switches/index.json`.
  One file holds every entry, so no per-entry download or commit pin. Limit 256 KiB; invalid
  entries are dropped and logged; used only if `generated` is newer than the embedded one.
- **Cache:** `%LOCALAPPDATA%\led-setter\switches\index.json`, refreshed on the first picker open
  of each run, when the cache is older than 24 h. No polling, no request at start.
- **Yours:** `%APPDATA%\led-setter\switches\<slug>.json`, one calibration, id `yours/<slug>`,
  written atomically (temp file + rename).
- **CI:** `cargo xtask switches check` on PRs (schema, limits, path = id, gains, unique ids,
  the maker `yours` reserved, the index parses and fits the 256 KiB limit; a stale index only
  warns); `cargo xtask switches index` on push to `main` (`index-bot.yml`, shared with presets);
  bot commit only if the index changed. Same job permissions as presets. The release build runs
  `switches index --check`: the app embeds the file, so a stale one blocks the release.
- **Download:** `Index::check_download_at` refuses a list dated more than a day ahead of the
  clock (a far date would block every later update) and a list with no usable entry when the one
  in use has some.
- **Reserved:** the maker `yours` is for files on the user's computer, never a list entry.
- **Share:** Export writes the file; the README asks for a PR that adds it or appends the
  calibration to the existing switch file.

### 4.3 Per board

`devices.json` schema 1 → 2 adds a `switches` list of `{ key: DeviceKey, switch: SwitchSetting }`,
kept apart from the layouts (a board can have a switch without a remembered layout, and forgetting
the layout keeps the switch); no entry = no correction. `SwitchSetting { id: String, name: String,
gains: [f32; 3], keys: BTreeMap<KeyId, KeySwitch> }` with `KeySwitch { id, name, gains }` for a key
that has another switch than the board (§7).

- Gains are a snapshot: the daemon needs no list, and a list update never changes output
  without the user. Optional: offer "Update" when the list median differs by > 0.02.
- Schema 1 loads with an empty `switches` list. An older build sees schema 2 as `UnknownSchema` and
  keeps the file (existing rule), so a downgrade never drops the setting.
- Each `switches` entry is read on its own: one this build cannot read (an unknown `KeyId`, a
  changed shape) or that fails validation is left out and logged with its reason (`warn`, by
  `DevicesStore::load`); the layouts and the other settings stay. That setting is gone from the
  next save, so any change to the shape of `SwitchSetting` or of what it holds (a new `KeyId`, a
  new field) must bump `DEVICES_SCHEMA`.

## 5. Calibration by eye

### 5.1 Algorithm (`core::switches`, pure, unit-tested)

1. Start at `c = (u, v)` of the board's current switch, else `(0, 0)`; step `s = 0.4`.
2. Show 9 candidates `c + (i·s, j·s)`: column `i` −1..1 cooler → warmer, row `j` −1..1
   greener → more magenta.
3. The user picks the cell that looks most like plain white: `c` = that cell, `s = s / 2`.
4. Rounds use `s = 0.4, 0.2, 0.1`: reach ±0.7 per axis, final resolution ±0.05 (±3.5 %).
5. "None look white" (round 1) repeats with `s = 0.8`. Back restores the previous `(c, s)`.
   `u, v` clamp to ±1.2.

### 5.2 What the board shows

- **Cells:** 1u keys of the rows holding KeyQ, KeyA, KeyZ, split by key centre into 3 equal
  bands. In each row the leftmost key of the middle and right cells stays off as a gap.
  60HE: 2–4 keys per cell. `cal_blocks(&Layout) -> [Vec<KeyId>; 9]`, tested on every layout in
  `provider-wooting/layouts`.
- **Colour:** each cell shows `160 × gains(candidate)`; all other keys are off. 160 (63 %) is
  fixed: a 0.1 step (7 %) exceeds one RGB565 step (5 % at 160), and it stays comfortable. Test
  frames skip the user's brightness and the stored correction.
- **Keys left out** of the correction show `160 × (1, 1, 1)`, the uncorrected test white, in every step: they are
  the white to match. In a round, one that lies in a block shows its candidate instead, or a candidate would be missing.
- **No flashing:** the board changes only on a user action, with a 280 ms cross-fade; none when only the keys left out
  change. The wheel and the sliders send ≤ 30 frames/s with no on/off change.
- **Restore:** an engine override, as the layout check; the draft and profile are never
  touched. When it ends (Save, Cancel, Esc, GUI disconnect, unplug, 10 min idle) the next frame
  renders the active profile with the stored correction.

### 5.3 Result step: fine-tune and save

- Every key of the board shows one white, `160 × gains(u, v)`. Reached by "Use this" after round 3 (starts at the
  result) or "Adjust by hand" (starts at the start point). Reset, or a double click on the wheel, returns to that start.
- **One value, two controls:** the flow stores `(u, v)` only; the wheel and the sliders are both read from it, so they
  cannot drift apart. Both cover exactly what a switch can hold: `|u| ≤ 1` and `|u| + |v| ≤ 2`, which is one gain at
  0.25. The search of the rounds keeps its own limit of ±1.2.
- **Wheel** (`crates/gui/src/switches/wheel.rs`): white in the middle, hue around, strength outwards.
  - `strength = 1 − smallest gain = 0.75 × r^1.5`, `r` from 0 to 1. Most housings need up to a quarter; with 1.5
    that has the inner half of the wheel. With a square the first steps from white would be too small to see.
  - The hue at the right is 30° and runs counterclockwise: warm right, green up, cool left, pink down, as the nine blocks lie.
  - The picture is drawn once per size, in pixels of the screen. The handle has the colour `gains × 255`.
  - Words: "White", or "A little" (up to 30 %), "Quite" (up to 50 %), "Very" with the hue, and the strength in %.
- **Sliders** Cool to warm (`u`, ±1) and Green to pink (`v`, ±2), step 0.05. A slider never moves the other one: it
  stops where the two together reach the strongest correction.
- **Keys left out** ("Leave out"): for lights that do not shine through the switch, such as those beside the switch
  of a 60HE+ space bar. They are chosen on the stage, the space bar also with one button, and show plain white at once.
- Name (default "<switch name> (calibrated)", ≤ 64 chars), Author (optional, remembered).
- Save writes the Yours file, sets the board's switch and the keys left out in one `SetSwitch`, ends the override and
  shows a toast with Undo (restores both; the file stays). The file never holds keys. Leaving without Save changes
  nothing. Export… writes the same file anywhere; Import… (picker footer) validates like CI.

## 6. Screens

The switch part of keyboard setup is in [DESIGN.md](DESIGN.md) §5.10: the Switches column shows the switch and its status, with Change and Make white look white. The status words are those the code shows:

- No switch: "Colours are sent as they are".
- Unmeasured: "Not measured yet".
- Unverified: "Measured by one person", or "Measured once" when keys are left out (the column is narrow).
- Verified: "Measured".

Then the keys: "space bar left out", "2 keys left out", "space bar and 2 keys left out", and "1 key differs" for keys with
another switch. Keys left out are not named while the board itself has no correction.

The switch picker lists Yours, then one group per maker. Its footer shows the age of the list in use, or "Online list not loaded. This is the app's own." when the online list could not be had.

## 7. IPC and daemon

Added in protocol 7; the current number is in [ARCHITECTURE.md](ARCHITECTURE.md). `DeviceEntry` gains `switch: Option<SwitchSetting>`.

```rust
SetSwitch { device: DeviceId, switch: Option<SwitchSetting> }       // persists, applies next frame
ShowCalibration { device: DeviceId, pattern: CalibrationPattern, plain: Vec<KeyId> }   // first call starts the override
EndCalibration { device: DeviceId }                                 // restores
enum CalibrationPattern { Grid { center: [f32; 2], step: f32 }, Uniform { uv: [f32; 2] } }
```

- Validation: gains finite, in range, max 1.0; `step` in `0.05..=0.8`; `|u|, |v| ≤ 1.2` for a grid; a uniform
  colour has the limits of §5.3. `plain` holds the keys left out: at most `MAX_OVERRIDE_KEYS`, keys the layout lacks are
  ignored, absent means none. It joined protocol 9 before that was released, so the number stayed.
- Calibration and layout check exclude each other: there is no `Busy` variant, the reply is
  `Error` with a message. One calibration per device, owned
  by the connection that started it; it ends when that connection closes.
- `engine/calibration.rs` owns the override frame and cross-fade; colours from
  `core::switches::{cal_blocks, grid_candidates, from_uv}`.
- **Per-key (v1, owner 2026-12-20):** `SwitchSetting.keys: BTreeMap<KeyId, KeySwitch>`, applied per
  key (the key's `gains` replace the board's); `KeySwitch { id, name, gains }` is a snapshot like the
  board's, so the GUI shows which switch a key has without the list. A key's gains apply to every LED slot it owns:
  an override on `Space` scales every slot `Space.n` of a 60 / 80 % board (the slot reads `Space`
  through `key::lookup`; there is no `KeyDef.extra_leds` field, see [SPACE-LEDS.md](SPACE-LEDS.md)). `SetSwitch` always carries the full setting, overrides included.
- **Keys left out** are such entries with the id `none/none` and neutral gains; there is no field of their own. A new
  board switch keeps them, also after "No correction"; a key let back in has the board's switch.

## 9. Owner answers (2026-12-20)

1. The owner's switch is the Gateron Magnetic Jade, on a Wooting 60HE+ (ANSI).
2. Both the built-in list and the online list ship in v1.
3. Test white at a fixed 63 %.
4. The owner doesn't mix switches, but per-key correction ships in v1 for others: the
   `SwitchSetting.keys` override of §7, with a GUI to pick keys and give them another switch.
5. Unmeasured switches are listed, marked unmeasured.
