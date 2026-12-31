# provider-wooting

Wooting RGB SDK v1.8.0 (`wooting-rgb-sdk64.dll`, MPL-2.0, not redistributed) loaded at run time with
`libloading`. `ffi.rs` holds the declarations under an MPL-2.0 header.

- DLL path: `LAMPKEY_WOOTING_DLL` (development: any file, hashed as found; the factory's `library_override`), else the
  `wooting-rgb` entry of `providers\installed.json`, which the daemon reads (`catalog::Installs`, architecture "Install
  flow") and passes to `load`. Neither: `NotInstalled`. The file's
  SHA-256 is checked against the entry's hash before `LoadLibrary` (flag `SEARCH_SYSTEM32`, absolute path). The hashed file is opened with `FILE_SHARE_READ` and held until
  the load returns, so it cannot change between check and load; mismatch or load error: `LoadFailed`.
- Catalog entry (`catalog/catalog.json`): zip `0cba843f1d4e58762d51b8d9371c28e31962b5484bea3cf07345444c306f08a2`, DLL
  `d01e9bbd4d05a826e9e0054561a5f61787fa18efcd122142f7dbf79fa254bec9` (Authenticode valid).
- Hardware check: `cargo run -p brands --example hw -- wooting-rgb`, as for every brand (colours, then every key; it
  needs `LAMPKEY_WOOTING_DLL`). What is Wooting's own: `cargo run -p provider-wooting --example wooting_hw` (writes red,
  a gradient, times writes, tests `rescan`, then resets).
- Space bar check: `cargo run -p provider-wooting --example wooting_hw -- space-order` writes each `Space.n` of the layout in its
  own colour (everything else black) and holds it 5 s. On a 60HE: red, orange, green, blue from left to right; see
  `docs/SPACE-LEDS.md` section 8.
- Space bar LEDs: a 60HE has four lights under the space bar, two each side of the switch: cells `[5, 4]`, `[5, 5]`,
  `[5, 7]`, `[5, 8]` from left to right, none at the switch's `[5, 6]`. Confirmed on a 60HE+ ANSI (owner, 2026-12-22).
  The layout files give each light its own key (`Space.1`, `Space.2`, `Space.4`, `Space.5`), an equal part of the bar
  each; `Space` stays the physical key in the GUI and Raw Input. The 80HE ANSI and ISO have the same four (not checked
  on a board); the 60HE V2 and 80HE JIS keep five until checked. Full-size and TKL boards have no LED there (SDK matrix
  picture) and keep one `Space` key; split-space layouts stay one cell per key (split undocumented). Sources and the
  whole list: `docs/SPACE-LEDS.md` section 3.

## SDK facts (from the v1.8.0 source, confirmed on hardware)

- `wooting_rgb_array_set_full` always reads **6 x 21 x 3 = 378 bytes**, row-major with a stride of 21 cells, whatever the
  model's `max_columns` (60HE: 14). `buffer.rs` fills only the cells a key uses; the rest stay black. Colors are cut to RGB565 by the SDK (it masks the low bits: 5 bits red and blue, 6 green), so `dither.rs` dithers them in time before `buffer.rs`: while writes come less than 25 ms apart (a write up to 50 ms after a fast one still counts), the part cut off is carried to the key's next frame (a key whose color did not change keeps its output); slower frames are rounded to the nearest level. `write_still` (a frame that stays: the scene has no timer) rounds every key and drops the carry, so a fade ends on the same level as its untouched neighbours. Black and full-scale values pass exactly.
- `WOOTING_USB_META` has **no serial and no PID**. `DeviceId` is `wooting:<model slug>:<ordinal>`, the ordinal
  counting boards of that model in enumeration order (so a board of another model plugged in ahead does not rename it; unknown
  models share one counter). The SDK index is kept apart for `select_device`. The model comes from the `model` string, else `device_type`.
- `wooting_rgb_reset_rgb` resets the selected board only: `Provider::restore` uses it (select, reset); `release()` resets all
  boards and is for quit only.
- `wooting_rgb_reset` and `wooting_rgb_close` are the same call: reset every board's LEDs, close every handle.
- A failed write makes the SDK close all handles, call the disconnect callback and report zero devices.
- While any handle is open, `wooting_rgb_kbd_connected` never looks for new boards.

## What the owner's board reports

| Field | Value |
|---|---|
| model | `Wooting 60HE+` |
| device_type | 3 (`DEVICE_KEYBOARD_60`) |
| layout | 0 (ANSI) |
| max_rows x max_columns | 6 x 14 |
| led_index_max | 116 |
| v2 interface / small packets / multi report | true / true / true |
| serial | not exposed |
| USB (derived from the model table) | `31E3:1320` |

## Timing (debug build, Windows 11, board idle)

300 distinct full-board writes: 4.78 s, **62.7 fps**, 16.0 ms per write (min 15.99, p99 16.09, max 16.14).
Each write blocks about 16 ms, so the SDK or board paces at about 62 fps. `max_fps = 60`. An identical frame is skipped in about 20 us.

## Disconnect and rescan

- `write_frame`: if `select_device`, `array_set_full` or `array_update_keyboard` returns false, the provider sets a flag and
  returns `Disconnected`. The SDK's disconnect callback sets the same static flag. While it is set, `write_frame` returns
  `Disconnected` and `devices()` returns an empty list, both without touching the SDK (an SDK write re-enumerates USB each call).
- `rescan()`: `wooting_rgb_close` (drops all handles, restores the boards' own lighting for a moment), clear the flag,
  `wooting_rgb_kbd_connected` (fresh enumeration), re-read the metas. Measured about 130 ms. The caller then re-sends the frame
  (the last-frame cache is cleared).
- Tested on hardware: closing the SDK behind the provider's back (same SDK state as after a failed write) gives
  `Disconnected` on the next write, an empty `devices()`, and `rescan()` recovers with a successful write.
- **Owner to test:** physically unplug and replug the board with the daemon running (the real failed-write path, the USB arrival Windows reports, 2 s target).
- Wootility running at the same time may overwrite LEDs; not tested here.
