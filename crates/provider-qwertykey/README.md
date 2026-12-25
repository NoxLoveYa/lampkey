# provider-qwertykey

The QwertyKey QK61 HE Phantom White (60% ANSI, Hall effect), lit over USB HID. There is no vendor library.

**Nothing here has been tried on the hardware.** Everything below was read from the vendor's files, without running
any of them. The keyboard test in the app is how it gets confirmed.

## Sources

- **Web app:** the vendor's web configurator (QK HE Studio), downloaded on 2026-12-25: `app.js`, `peripherals.js`,
  `firmware-manifest.js`, `firmware-updater.js`, `assets/hid-manager.min.js` and its layout data for the PL board.
- **Firmware:** `qk61he-pl-3.22.04.bin`, the image that web app offers for the Phantom, 163406 bytes, SHA-256
  `f427caa7eea9dcdf4b4967222eadf89c2945bd850d760d96be5ec2eff3542bb7`, disassembled.

## Facts

| Fact | Source |
|---|---|
| USB vendor id `2E3C`; the lights are on the HID collection with usage page `FF1B`, usage `0091` | web app |
| Product ids `C365` to `C368`; the PL board on 3.22.04 shows as `2E3C:C368`, "QK61HE" | web app |
| Other models of this vendor use the same ids, so only the model text decides what is written | web app |
| Reports are 64 bytes with id 1, in both directions | web app, firmware |
| Command 13 answers twice; the reply with 0 in byte 3 holds the text `W669,01,KB,ML,CK61USQMHMHEARGB,V3.22.04` | firmware |
| `CK61USQMHMHEARGB` is the Phantom (PL); `QK61USQMJDLHEARGB` (AL) is another model | web app |
| Command 7 reads the lighting and writes it. A write is saved in flash; the sleep timer byte is not read | firmware |
| Command 9 with set 2 writes the live colours, in RAM. Pages of 18 slots; the last one selects set 2 and mode 10 in RAM and repaints | firmware |
| Command 9 with set 0 or 1 writes colour sets saved in flash. **This crate cannot build such a report** | firmware |
| Command 9 with 32 reads the selected set; 128 and 129 read sets 0 and 1 | firmware |
| A colour's slot is row × 22 + column; slot 119 is a decorative LED, left dark | web app |
| With the lights off or at brightness 0, live colours do not show | firmware |
| A page write does not start mode 10 the way command 7 does | firmware |

The layout has the usual ANSI 60% key widths. The web app draws the bottom row differently; only the slots are taken
from it.

## What follows from them

- **Two ways to send.** Colour pages only; or command 7 to mode 10 first, for a board that shows nothing with pages
  alone. The keyboard test tries the second when the first shows nothing, and the one that worked is kept.
- **Putting the lighting back** is one command 7 with what was read before the first change.
- **A board in its custom mode (10) never gets command 7.** That command also saves which set is selected, and after
  our pages that is set 2, which is empty after a replug. Its own set is read before the first change and shown again
  as live colours; a replug selects it again.
- **A board in another mode** ends with set 2 saved as the selected one. Nothing shows that until its custom mode is
  chosen, which may then be dark. The keyboard's own key for the custom mode selects set 0 again (firmware).
- **Never sent:** the serial number command, anything to the bootloader (`2E3C:2F00`), and any write to sets 0 or 1.

## Without the keyboard

A debug build started with `LED_SETTER_FAKE_QK61=1` drives a keyboard that exists only in software (`src/fake.rs`),
and no real one. It does what the firmware was read to do, so it shows that the app and this crate agree with that
reading, not that the reading is right. It unplugs itself about 8 s after its lighting was given back and returns 4 s
later, for the replug step of the test.

## Unproven until a real board answers

- That the replies come as described, and how fast. The 30 frames per second are a guess.
- That live colours show, by which way, and in red-green-blue order.
- That live colours stay when nothing more is sent.
- That nothing written here ends up in flash. The test reads sets 0 and 1 before and after, and stops if they differ.
- That every key lights and reports as the layout says.
