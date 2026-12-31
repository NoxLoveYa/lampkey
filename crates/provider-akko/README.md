# provider-akko

Akko keyboards, lit over USB HID on [the shared code](../../docs/ARCHITECTURE.md#light-over-hid-no-vendor-library). There
is no vendor library.

**Nothing here has been tried on the hardware.** So no release has it: the one model, the 5075 V3 HE, is only in a build
with the cargo feature `untested-boards`, and so are its brand, USB ids and layout. If you have the board,
[try it](#try-it-on-your-board).

The **5075 V3 HE** (75% ANSI with a knob, Hall effect) shows **one colour** on the whole board: there is no live way to
light single keys. The window does not say so yet; it draws each key in its own colour.

## Sources

The protocol facts come from the notes of two projects. Only facts were taken from the documents: no code, comments or
data files.

- [`echtzeit-solutions/monsgeek-akko-linux`](https://github.com/echtzeit-solutions/monsgeek-akko-linux),
  `docs/PROTOCOL.md`: transport, commands, checksums, the announcements.
- [`dniminenn/sharkfin`](https://github.com/dniminenn/sharkfin), `docs/PROTOCOL.md` and `docs/BOARDS.md`: the device
  ids of this model, the command family, the lighting and key matrix packets.
- The maker's user manual (`Akko-5075-V3_HE-User-Manual-20251113.pdf`): the layout. It is titled "5075B V3 HE".

## Facts used

| Fact | |
|---|---|
| USB `3151:5030` (device id 3357) and `3151:502F` (device id 2807). Other models share these ids, so only the device id decides what is written | |
| Lights: usage page `FFFF`, usage `0002`, feature reports, report id 0, 64 bytes. Announcements: usage page `FFFF`, usage `0001`, input report id 5 | |
| Command in byte 0; checksum `255 - (sum & 255)` at byte 7, or at byte 8 for command `07` | |
| `8F` device id and firmware version, `80` revision, `84` profile, `87` lighting, `88` edge light, `8A` key matrix | read only |
| `07` sets mode, speed, brightness, options and colour, and the keyboard saves it | |
| `0E` streams one colour in mode 21 ("screen sync"); not saved | |
| A save is announced by `05 0F 01`, then `05 0F 00` | |

**Built:** `8F`, `87`, `07` and `0E`, in `src/packet.rs` and `src/packet/`; the others have no code. **Never sent:** the
per-key picture and animation (`0C`, `12`), anything else that changes the keyboard, and anything to the bootloader
(`3151:502A`). Command `07` carries three things only: mode 21, the lighting exactly as the keyboard reported it, and
for a board whose own lighting is lost the fixed colour (mode 1) in white.

## What it does

- **Asked first.** The device id (`8F`), then the lighting (`87`), which is what the board gets back. A device id other
  than 3357 and 2807, or a lighting outside the documented ranges, leaves the board alone.
- **One colour from a frame** (`src/he5075/colour.rs`): keys count by the fourth power of their brightness, and more
  near the middle of the board. A few lit keys do not drown in the dark ones, and a rainbow stays a colour that changes.
- **Command `07` is saved**, so it is sent once to switch to mode 21 (not at all when the keyboard is there already),
  never per frame, and once to give the lighting back. A colour (`0E`) is sent only when it changed.
- **A reply can be the one before** (`src/talk.rs`), or the question itself: a reply has the question's command and is
  not the question, and the device id is asked before the lighting, so that no lighting read earlier is taken for the
  one the board has now.
- **A crash, a power cut or an unplug while lit** leaves the keyboard in mode 21, saved. Replugged while Lampkey runs,
  it still gets its own lighting back, as read before (without a serial number, only in the same port). Else a keyboard
  found in mode 21 gets the fixed white at the end, and what it had before is lost. So it is after a crash, and with a
  keyboard that another program left in that mode.
- **Reports are kept 12 ms apart**, and 100 ms pass after a saved one. The layout is `Guessed`: the board says its
  model, not ANSI or ISO.

## Try it on your board

You need Windows, the keyboard and [what builds Lampkey](../../CONTRIBUTING.md#build-and-run).

1. Use the USB cable with the switch on the keyboard at **USB** (not Win or Mac). Quit Lampkey, and close the Akko or
   MonsGeek software.
2. Give the keyboard a lighting you will recognise, with its own keys (Fn + Home, PgUp, End or PgDn), and write down
   the effect, colour and brightness.
3. Run `cargo run -p brands --features untested-boards --example hw -- akko-hid`, and answer `y`. Do not press Fn or
   turn the knob while it runs, and let it finish: Ctrl+C leaves the keyboard in mode 21.
4. What should happen: it lists `Akko 5075 V3 HE`; the whole board turns red, green, then blue, for 2 s each; then a
   key name is printed every 0.4 s while **the whole board stays white** (one colour, so that is right); then your own
   lighting comes back.
5. Run it once more: the line that ends in `lighting: mode …` must read as in the first run.
6. Unplug the keyboard and plug it in again: your lighting must still be there.
7. If all of that works, `cargo run -p lampkey --features brands/untested-boards`: choose looks, lock and unlock, sleep
   the PC and wake it, quit. After quit the board must show your own lighting.
8. Start the app again, unplug and plug in while lit (it must light again), and quit: your own lighting must come
   back.
9. Last, as it loses your lighting: start the app, unplug while lit, quit Lampkey, plug in again, then start and quit
   it. The keyboard should show plain white: set your own effect again with its keys.

Report in an [issue](https://github.com/NoxLoveYa/lampkey/issues):

- All that `hw` printed, both runs. It has the device id, the firmware and the lighting as the board said it.
- The colours you saw, in their order, and whether red looked red (not green or blue).
- Whether your lighting came back with the same effect, colour, brightness and speed, also after step 6.
- Whether your keyboard is ANSI or ISO, and anything that differs from the layout in the app.
- What went wrong in steps 7 to 9, if anything, and `daemon.log` from `%LOCALAPPDATA%\lampkey\logs`.
- If it says `no keyboard to light`: the lines above it, such as `… boards and … interfaces, none is opened`.

## Where the two documents disagree or leave doubt

- **The options byte.** One says low nibble 8 is rainbow and 7 the fixed colour; the other says it differs per board and
  that this kind of Akko board reads 7 as rainbow and 8 as fixed. We send 8 for the fixed white.
- **Command `80`.** A firmware revision in one; zeros over the cable on this family in the other. Not asked.
- **Command `8A`.** One gives no request format. The other gives the last byte as the operating system in one section and
  as the sub-layer in another. One says every read echoes its command; the other says these pages do not. Not asked.
- **Announcements.** Only one describes them, and it also says wired events come as feature reports in one table. Not
  listened to.
- **Mode 21 on this model.** Sister boards have it; the maker lists only modes 1 to 12 and 14 to 19 for this one.

## Unproven until a real board answers

- That the interface is as described, with a feature report of 65 bytes and no input report: else it is not opened.
- That the replies come as described, and how fast. The 12 ms, the 100 ms and 30 frames per second are guesses.
- That mode 21 exists, shows the streamed colour in red-green-blue order, and keeps it when nothing more is sent.
- That nothing streamed is saved in the keyboard.
- That the lighting reads back and is given back as it was, also for a mode that uses a picture of single keys. One
  keyboard of another maker on this chip stores colours scaled, where giving back what was read would darken them.
- No firmware version is refused, as none has been tried. With the first tried one, that is the one to accept.
- The layout: taken from the manual's drawing (the "B" model's), with the usual 75% widths. An ISO version may exist; it
  is not built. With one light, nothing on the board confirms where a key is.
- If an effect is chosen on the keyboard while Lampkey runs, the board leaves mode 21 and shows that effect until the
  light is switched off and on, the board is plugged in again or the PC sleeps.

## Without the keyboard

The tests have a stand-in (`src/tests/board.rs`). It answers as the notes describe, so it shows that this crate agrees
with that reading, not that the reading is right.

## Another model

What is asked of every board and how its lighting is read and given back is in `src/lib.rs`, `src/talk.rs` and
`src/packet.rs`. A model adds a module with its `AkkoModel` (device ids, product ids, layout, the lighting that shows
frames and the default) and its `Frames` (how a frame goes out), its packets in a module below `src/packet/`, a line in
`MODELS`, and its layout files. While nobody has tried it, that line, the module and the packets are behind
`untested-boards` and the files are in `layouts-untested/akko/`. Once tried: no gate, the files in `layouts/akko/`, and
`"akko"` above `untested:` in [`crates/brands/src/lib.rs`](../brands/src/lib.rs).
