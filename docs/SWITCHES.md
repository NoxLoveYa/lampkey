# Switches and colour correction

Some switch housings tint the LED light. Gateron magnetic switches with a turquoise bottom
housing absorb red, so white comes out cyan. led-setter corrects this on the keyboard only.
The preview, the editor and every colour in the GUI stay as authored.

Mockup: `mockup/switches.html?state=devices|picker|cal-1|cal-3|manual|saved` plus `&theme=light`;
shots in `mockup/shots/switches-*.png`.

## 1. Decisions

| Topic | Decision |
|---|---|
| Model | Three per-channel gains (white balance), normalised so the largest gain is 1.0. |
| Where | Daemon output stage, fused with brightness, before dither and the RGB565 write. |
| Scope | Per board, in `devices.json` (schema 2). Per-key correction is optional (§7). |
| Detection | Not possible (§2). The user picks a switch from a list, or calibrates by eye. |
| Calibration | 3×3 grid of candidate whites on the keyboard, step halves each round, 3 rounds, then optional sliders. |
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
  wootility, gains, status, n }] }`. CI sets `gains` = per-channel median, renormalised, and:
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
- **Cache:** `%LOCALAPPDATA%\led-setter\switches\index.json`, refreshed when the picker opens
  and the cache is older than 24 h. No polling, no request at start.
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
- **No flashing:** the board changes only on a user action, with a 280 ms cross-fade. Sliders
  send ≤ 30 frames/s with no on/off change.
- **Restore:** an engine override, as the layout check; the draft and profile are never
  touched. When it ends (Save, Cancel, Esc, GUI disconnect, unplug, 10 min idle) the next frame
  renders the active profile with the stored correction.

### 5.3 Result step: fine-tune and save

- Sliders Cool ↔ Warm (`u`) and Green ↔ Magenta (`v`), −1.2..1.2, step 0.05. All cell keys
  show one white, `160 × gains(u, v)`. Reached by "Use this" after round 3 (starts at the
  result) or "Adjust by hand" (starts at the start point). Reset returns to that start.
- Name (default "<switch name> (calibrated)", ≤ 64 chars), Author (optional, remembered).
- Save writes the Yours file, sets the board's switch, ends the override and shows a toast
  with Undo (restores the previous setting; the file stays). Export… writes the same file
  anywhere; Import… (picker footer) validates like CI.

## 6. Screens

**Devices row** (`switches-devices.png`, `switches-saved.png`): each keyboard row gets a
second line in the same grid (36 / 1fr / 196 / 156): "Switches" and the gains in column 2, the
picker in 3, "Calibrate…" in 4.

- No switch: picker "No correction", meta "Colours are sent as they are".
- Unmeasured: warn note "No correction measured for this switch yet"; Calibrate is primary.
- Unverified: neutral chip "Unverified" next to the gains. Yours: tag "Yours".
- Disconnected: picker works (saved for later); Calibrate disabled, "Connect the keyboard to calibrate".

**Picker** (`switches-picker.png`, `-light`): a popover, not a native select (it needs groups
and chips), 340 px wide, ≤ 372 px tall, search on top. Groups: No correction; Yours (empty:
"Switches you calibrate appear here."); one per maker. Item: name, housing, status chip
(Verified ok / Unverified neutral / Not measured warn, icon + text). Footer: Import… and the
list age, or "Online list unavailable. Showing the built-in list." No match: "No switch
matches. Calibrate yours."

**Calibration dialog** (`switches-cal-1.png`, `switches-cal-3.png`, `switches-manual.png`):
720 px, layout-check pattern (header, pips for 3 rounds, body, footer).

- Left: schematic of the user's layout, plate dark, cell keys neutral grey, lettered A–I,
  the pick outlined. It never shows candidate colours: the screen cannot show the housing.
- Right: "Look at the lit keys on your keyboard. Pick the block that looks most like plain
  white." and a 3×3 radio grid A–I with direction words.
- Footer: Adjust by hand, Back, Cancel, Next (disabled until a pick; "Use this" in round 3).
  Result step footer: Reset, Back, Cancel, Export…, Save.
- Errors: device lost → "Keyboard disconnected. Your lighting is unchanged." + Close; layout
  check running → "Finish the layout check first."

**Keyboard and focus:** picker opens on Enter / Space / Alt+↓ with focus in search; ↑ / ↓,
Enter, Esc inside, focus returns to the button. Grid: arrows move the pick (roving tab stop),
first focus E; names like "C, warmer, greener". Enter = Next, Alt+← = Back, Esc = Cancel and
restore. Sliders: ← / → ±0.05, PgUp / PgDn ±0.2.

**Motion:** popover and dialog 280 ms, pips 200 ms, ease `cubic-bezier(0.22,1,0.36,1)`;
reduced motion zeroes GUI durations, not the board's cross-fade. Light theme: same structure,
schematic plate stays dark.

## 7. IPC and daemon

Protocol 6 → 7. `DeviceEntry` gains `switch: Option<SwitchSetting>`.

```rust
SetSwitch { device: DeviceId, switch: Option<SwitchSetting> }       // persists, applies next frame
ShowCalibration { device: DeviceId, pattern: CalibrationPattern }   // first call starts the override
EndCalibration { device: DeviceId }                                 // restores
enum CalibrationPattern { Grid { center: [f32; 2], step: f32 }, Uniform { uv: [f32; 2] } }
```

- Validation: gains finite, in range, max 1.0; `step` in `0.05..=0.8`; `|u|, |v| ≤ 1.2`.
- Calibration and layout check exclude each other: there is no `Busy` variant, the reply is
  `Error` with a message. One calibration per device, owned
  by the connection that started it; it ends when that connection closes.
- `engine/calibration.rs` owns the override frame and cross-fade; colours from
  `core::switches::{cal_blocks, grid_candidates, from_uv}`.
- **Per-key (v1, owner 2026-12-20):** `SwitchSetting.keys: BTreeMap<KeyId, KeySwitch>`, applied per
  key (the key's `gains` replace the board's); `KeySwitch { id, name, gains }` is a snapshot like the
  board's, so the GUI shows which switch a key has without the list. A key's gains apply to every LED slot it owns:
  an override on `Space` scales all 5 slots `Space.1..5` of a 60 / 80 % board (the slot reads `Space`
  through `key::lookup`; `KeyDef.extra_leds` is gone, `docs/SPACE-LEDS.md`). `SetSwitch` always carries the full setting, overrides included.

## 8. Work split

| # | Brief | Needs | Check |
|---|---|---|---|
| 1 | core `switches.rs` (gains, uv, `Correction::apply`, `grid_candidates`, `cal_blocks`, validate), `switch_index.rs`, `devices.json` schema 2, protocol 7, per-key `keys` map | main | `cargo test -p led-core` |
| 2 | daemon: gains in `render.rs`, `SetSwitch`, `engine/calibration.rs` | 1 | unit: gains applied, preview raw; override ends on disconnect, unplug, timeout |
| 3 | `switches/`, README, `xtask switches check/index`, CI, unmeasured entries | 1 | CI fails on a bad file; index regenerates identically twice |
| 4 | GUI: Devices switch line, picker (embedded, Yours, Import) | 1 | manual pass over §6 row and picker states |
| 5 | GUI: calibration dialog, result step, Save / Export | 1, 2 | owner calibrates the Gateron board end to end |
| 6 | GUI: online list fetch and cache | 4, m3-catalog | offline and oversize cases against a local fixture |

2, 3 and 4 run in parallel after 1; their test runs start together.

**Must:** §3–§7, per-key gains and the online list (§9). **Optional:** matrix, Before/after toggle
in the result step, "Update" on a changed median, reading Wootility's Selector.

## 9. Owner answers (2026-12-20)

1. The owner's switch is the Gateron Magnetic Jade, on a Wooting 60HE+ (ANSI).
2. Both the built-in list and the online list ship in v1 (step 6 is must).
3. Test white at a fixed 63 %.
4. The owner doesn't mix switches, but per-key correction ships in v1 for others (must): the
   `SwitchSetting.keys` override of §7, with a GUI to pick keys and give them another switch.
5. Unmeasured switches are listed, marked unmeasured.

Protocol: main is at 6 after M3, so this change makes it 7.
