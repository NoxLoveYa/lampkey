# Add a keyboard brand

This page adds a made-up brand, Acme. Build, checks, licence and pull requests are in [CONTRIBUTING.md](../CONTRIBUTING.md).

Open an [issue](https://github.com/NoxLoveYa/lampkey/issues) first: which keyboard, which protocol or SDK, and whether you own the board. **A board nobody has tried is in no release.** Its crate can be merged behind the cargo feature `untested-boards` (see [Untried boards](#untried-boards)). Without a board, ask in the issue for someone who has one.

## Which kind

| Your keyboard | Path |
|---|---|
| Takes its light as HID reports that you know | [Over HID](#over-hid). No DLL, nothing for the user to install. |
| Needs the vendor's DLL, offered as a download | [With a vendor DLL](#with-a-vendor-dll) |
| Needs a DLL that only comes with the vendor's own software, or a packet now and then to keep its light | Not supported yet. Say so in the issue. |

## Names

| Name | Acme's | What it is |
|---|---|---|
| Crate folder | `crates/provider-acme` | Must begin with `provider-`. |
| Layouts folder | `acme` | The first part of every layout id (`acme/p6-ansi`). a-z, 0-9 and `-`. |
| `ProviderFactory::id()` | `acme-hid` | The id in the logs and in the catalog. Never change it after a release. |
| `ProviderFactory::name()` | `Acme` | The brand in the window and on the site. Every model name begins with it. |

The app, the window, the site and the checks take a new brand from the list in `crates/brands`. You change nothing in them. One exception: a key that has no name in `KeyId` ([`key.rs`](../crates/core/src/key.rs)) is added there.

## Register

Both paths. In `Cargo.toml`, under `[workspace.dependencies]`:

```toml
provider-acme = { path = "crates/provider-acme" }
```

In `crates/brands/Cargo.toml`, under `[dependencies]`:

```toml
provider-acme.workspace = true
```

In [`crates/brands/src/lib.rs`](../crates/brands/src/lib.rs), inside `brands!`, after the other brands and above `untested:`, the layouts folder and the crate:

```rust
"acme" => provider_acme,
```

## Untried boards

While nobody has tried the board, everything about it is behind the cargo feature `untested-boards`, as [`provider-akko`](../crates/provider-akko/src/lib.rs) is:

- The crate's `Cargo.toml` has it: `untested-boards = []` under `[features]`. The model and its USB ids are behind `#[cfg(any(test, feature = "untested-boards"))]`, so without the feature `usb_matches` lists nothing and the crate's own tests still run.
- Its layout files are in `layouts-untested/<brand>/`, not `layouts/<brand>/`.
- In `crates/brands/Cargo.toml` it joins the feature: `untested-boards = ["provider-akko/untested-boards", "provider-acme/untested-boards"]`.
- In `brands!` its line goes below `untested:`.
- To test and try it: `cargo test -p brands -p provider-acme --features untested-boards`, `cargo run -p brands --features untested-boards --example hw -- acme-hid`, and the app with `cargo run -p lampkey --features brands/untested-boards`.

Once a board was tried: take the gates and the feature out, move the layout files to `layouts/<brand>/` and the line in `brands!` above `untested:`, and accept only the firmware that was tried.

## Over HID

### What is done for you

[`HidProvider`](../crates/core/src/hid_provider.rs) and `platform` keep these whatever your code does:

- Only the exact USB ids you list are opened, and only an interface with the usage page, usage and report lengths you give. If an id has more or fewer such interfaces than boards, none is opened.
- A board is only asked until your `greet` says it knows it. A refused one is never sent light.
- A frame has one colour for each key of the layout.
- A failed or late report closes the board. It is opened again and greeted again, but not after a missed time limit: then it must be plugged in again.
- The board gets its own light back on restore, and on quit unless the user keeps the colours. A board that was never written to is left as it is.
- No other part of Lampkey writes to an interface while it is open for light.

### What you write

The trait [`HidBrand`](../crates/core/src/hid_provider.rs):

| Item | What it does |
|---|---|
| `type Board` | What you keep of one board: its own light above all. |
| `hid()` | The USB ids and the interface: usage page, usage, input and feature report lengths as Windows counts them (report id included; 0 for a kind of report the interface has none of). `send`: feature reports, or output reports of a length. `answer`: see the rules. |
| `greet()` | Asks the board what it is. `Known(Model)`, `InOurMode` (rule 6) or `Refused(why)`. The window shows `why` and adds ", so it leaves it alone." |
| `start()` | Optional. What must be set once before frames, such as a mode. |
| `show()` | Sends one frame: one colour for each key of `layout`, in its order. |
| `restore()` | Puts the board's own light back. |

In `Model`: `slug` and `name` name the model (`p6`, `Acme P6`), `layout` is the layout the board has, `status` is `Exact` if the board said which layout it is and `Guessed` if not, `matrix` is the size of the light matrix, and `max_fps` is what the board keeps up with.

And [`ProviderFactory`](../crates/core/src/provider.rs), as in the sample: `id`, `name`, `matrix_size`, `usb_matches` (the same ids as `hid()`, each with `pid_mask: 0xFFFF`) and `load`, which returns a `HidProvider`. Its comments have the optional methods. A model with several USB ids (one per mode) lists each in `boards` with the same `model` id, and overrides `base_usb` to give that id. Never list an id the board has while its firmware is updated.

### Rules for your code

1. **Ask before you write.** `greet` gets a port with no way to send light, but a question is a report too. Ask only what reads. The same bytes can mean something else on another board.
2. **Refuse any model or firmware you have not tried.** Another firmware can give a command another meaning. An untried board has no tried firmware yet: log it, and accept only the tried one afterwards.
3. **Build only the packets you need.** A bug cannot send a command that no code builds, such as a firmware update or a reset.
4. **Know what your board saves to flash, and never send that with a frame.** Flash takes a limited number of writes, and frames come many times a second. `start` sets a mode once: before the first frame on a link, and again after a restore or a system sleep.
5. **Keep no notes about the link in `Board`,** such as "the mode is on". `Board` outlives the link and a system sleep, so the note would be wrong. If you skip packets that have not changed, forget what you sent in `start`.
6. **Restore what the board has saved, not what it shows.** After a crash it still shows Lampkey's light. If the board saves your mode too and `greet` reads exactly that, keep the board's default and say `Greeting::InOurMode`. A board that was unplugged while lit then still gets its own light back: your `own_light_from` takes it from what was read before the unplug, and nothing else, as the link is a new one.
7. **Know how your board answers.** `AnswerBy::Input`: with its next input report. `AnswerBy::Feature { after }`: in a feature report, read after that time, so give it enough. Other programs' answers arrive too, and until the board has answered, a feature report can hold your own question or an earlier answer: `is_answer` takes only an answer to your question, never the question. Ask something else before you read what you will give back.
8. **Stay inside the time limits:** 200 ms for one report, 500 ms for a turn. A turn is all of `greet`, `start`, one `show` or one `restore`, waits included. `ask` with no answer is a miss. For a question a board may leave unanswered, use `try_ask` (200 ms, then `None`). The keyboards and the window wait while you do.
9. **Never try commands on a board to see what happens.** An unknown command can write flash or leave the board unusable. Take the protocol from the vendor's documents, from an open project (keep its licence), or from a USB capture of the vendor's program at work.
10. **Write in your crate's README** where each fact comes from, and which board and firmware it was tried on.

### The sample

Acme's P6 is made up, and so are its commands. It has six keys to keep the files short. A real layout has every key.

`crates/provider-acme/Cargo.toml`:

```toml
[package]
name = "provider-acme"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
publish.workspace = true
rust-version.workspace = true

[dependencies]
led-core.workspace = true

[dev-dependencies]
led-core = { workspace = true, features = ["testing"] }
```

`crates/provider-acme/src/lib.rs`:

```rust
//! Acme keyboards, written to over HID. Made up: the sample of docs/ADDING-A-BRAND.md.

#![forbid(unsafe_code)]

mod packet;
#[cfg(test)]
mod tests;

use std::io;

use led_core::{
    AnswerBy, AppId, Greeting, HidBoard, HidBrand, HidBus, HidLink, HidPort, HidProvider, Layout,
    LayoutStatus, LightHid, Model, Provider, ProviderError, Rgb, SendBy, VendorHid,
    provider::{LibraryRef, ProviderFactory, UsbMatch},
};

/// Vendor and product id of the P6 on its cable.
const P6: (u16, u16) = (0x1234, 0x0006);
/// What the board calls its model, and the only firmware of it that was tried.
const MODEL: u8 = 6;
const FIRMWARE: u8 = 3;
/// The effect a P6 comes with.
const DEFAULT: u8 = 1;

struct Acme;

impl HidBrand for Acme {
    /// The effect the board has saved: its own light.
    type Board = u8;

    fn hid(&self) -> LightHid {
        LightHid {
            hid: VendorHid {
                usage_page: 0xFF60,
                usage: 0x61,
                input_report: 33,
                feature_report: 33,
                boards: &[AppId { usb: P6, model: P6 }],
            },
            send: SendBy::Feature,
            answer: AnswerBy::Input,
        }
    }

    /// Only asks: this port cannot send light.
    fn greet(&self, _: &HidBoard, port: &mut dyn HidPort) -> io::Result<Greeting<u8>> {
        let info = port.ask(&packet::info(), &|a| a[1] == packet::INFO)?;
        if (info[2], info[3]) != (MODEL, FIRMWARE) {
            return Ok(Greeting::Refused(
                "Lampkey doesn't know this keyboard's firmware".into(),
            ));
        }
        let effect = port.ask(&packet::read_effect(), &|a| a[1] == packet::READ_EFFECT)?[2];
        let mut model = Model {
            slug: "p6",
            name: "Acme P6",
            layout: "acme/p6-ansi",
            status: LayoutStatus::Exact,
            matrix: (packet::ROWS, packet::COLUMNS),
            max_fps: 30,
            board: effect,
        };
        if effect != packet::LIVE {
            return Ok(Greeting::Known(model));
        }
        // Ours, which the board saved: a crash, a power cut or an unplug left it.
        model.board = DEFAULT;
        Ok(Greeting::InOurMode {
            model,
            // It was read before in this run: that effect, not the default.
            own_light_from: |effect, before| *effect = before,
        })
    }

    /// The effect that shows our colours. The board saves it, so it is never sent with a frame.
    fn start(&self, _: &mut u8, link: &mut dyn HidLink) -> io::Result<()> {
        link.send(&packet::set_effect(packet::LIVE))
    }

    fn show(
        &self,
        _: &mut u8,
        link: &mut dyn HidLink,
        layout: &Layout,
        frame: &[Rgb],
    ) -> io::Result<()> {
        let rows = packet::rows(layout, frame);
        rows.iter().try_for_each(|report| link.send(report))
    }

    fn restore(&self, effect: &mut u8, link: &mut dyn HidLink) -> io::Result<()> {
        link.send(&packet::set_effect(*effect))
    }
}

struct Factory;

/// What `crates/brands` registers.
pub const fn factory() -> &'static dyn ProviderFactory {
    &Factory
}

impl ProviderFactory for Factory {
    fn id(&self) -> &'static str {
        "acme-hid"
    }

    fn name(&self) -> &'static str {
        "Acme"
    }

    fn matrix_size(&self, model: &str) -> Option<(u8, u8)> {
        (model == "Acme P6").then_some((packet::ROWS, packet::COLUMNS))
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &[UsbMatch {
            vid: P6.0,
            pid: P6.1,
            pid_mask: 0xFFFF,
        }]
    }

    fn load(
        &self,
        _: Option<&LibraryRef>,
        hid: &'static dyn HidBus,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        // "acme" begins the device ids, "Acme" names a board that is left alone.
        Ok(Box::new(HidProvider::new("acme", "Acme", Acme, hid)))
    }
}
```

`crates/provider-acme/src/packet.rs`:

```rust
//! All that this crate can send: two questions, the effect and the colours. Report id 0 in front.

use led_core::{Layout, Rgb};

pub const INFO: u8 = 1;
pub const READ_EFFECT: u8 = 2;
/// Saved by the board.
pub const SET_EFFECT: u8 = 3;
/// The colours of one row, kept in the board's memory only.
pub const ROW: u8 = 4;
/// The effect that shows the rows.
pub const LIVE: u8 = 0x10;

/// The light matrix of the P6.
pub const ROWS: u8 = 2;
pub const COLUMNS: u8 = 3;

/// A row: the report id, the command, the row and three bytes a light.
type Row = [u8; 3 + 3 * COLUMNS as usize];

pub fn info() -> [u8; 2] {
    [0, INFO]
}

pub fn read_effect() -> [u8; 2] {
    [0, READ_EFFECT]
}

pub fn set_effect(effect: u8) -> [u8; 3] {
    [0, SET_EFFECT, effect]
}

/// One report for each row. A cell without a key stays dark.
pub fn rows(layout: &Layout, frame: &[Rgb]) -> [Row; ROWS as usize] {
    let mut rows = [Row::default(); ROWS as usize];
    for (number, row) in (0..).zip(&mut rows) {
        row[1] = ROW;
        row[2] = number;
    }
    for (key, color) in layout.keys.iter().zip(frame) {
        let (row, column) = key.matrix;
        let at = 3 + 3 * usize::from(column);
        rows[usize::from(row)][at..at + 3].copy_from_slice(&[color.r, color.g, color.b]);
    }
    rows
}
```

`crates/provider-acme/src/tests.rs`:

```rust
//! A stand-in P6, and the rules every brand without a vendor library keeps.

use led_core::testing::{StandIn, hid_rules};

use super::*;

/// The keyboard: its firmware, the effect it has saved and the colours in its memory.
#[derive(Clone, Debug, PartialEq)]
struct Board {
    firmware: u8,
    effect: u8,
    rows: [[u8; 9]; 2],
}

/// Takes one report as the board does, and gives its answer to a question.
fn take(board: &mut Board, report: &[u8]) -> Option<Vec<u8>> {
    match report[1] {
        packet::INFO => return Some(vec![0, packet::INFO, MODEL, board.firmware]),
        packet::READ_EFFECT => return Some(vec![0, packet::READ_EFFECT, board.effect]),
        // Setting an effect empties the memory of the colours.
        packet::SET_EFFECT => {
            board.effect = report[2];
            board.rows = Default::default();
        }
        packet::ROW => board.rows[usize::from(report[2])].copy_from_slice(&report[3..12]),
        _ => {}
    }
    None
}

#[test]
fn keeps_the_rules() {
    let known = Board {
        firmware: FIRMWARE,
        effect: 5,
        rows: Default::default(),
    };
    let stand = StandIn {
        usb: P6,
        unknown: Board {
            firmware: FIRMWARE + 1,
            ..known.clone()
        },
        other: Board {
            effect: 7,
            ..known.clone()
        },
        known,
        take,
        sets_mode: |report| report[1] == packet::SET_EFFECT,
    };
    hid_rules(|| Acme, &stand);
}

#[test]
fn a_colour_goes_to_the_cell_of_its_key() {
    let mut frame = [Rgb::BLACK; 6];
    frame[4] = Rgb::new(1, 2, 3);
    let [_, second] = packet::rows(&Layout::generic_grid(2, 3), &frame);
    assert_eq!(second, [0, packet::ROW, 1, 0, 0, 0, 1, 2, 3, 0, 0, 0]);
}
```

`crates/provider-acme/layouts/acme/p6-ansi.json`:

```json
{
  "id": "acme/p6-ansi",
  "name": "Acme P6 (ANSI)",
  "model": "Acme P6",
  "variant": "ANSI",
  "verified": false,
  "keys": [
    { "id": "KeyQ", "label": "Q", "rect": [0, 0, 1, 1], "matrix": [0, 0] },
    { "id": "KeyW", "label": "W", "rect": [1, 0, 1, 1], "matrix": [0, 1] },
    { "id": "KeyE", "label": "E", "rect": [2, 0, 1, 1], "matrix": [0, 2] },
    { "id": "KeyA", "label": "A", "rect": [0, 1, 1, 1], "matrix": [1, 0] },
    { "id": "KeyS", "label": "S", "rect": [1, 1, 1, 1], "matrix": [1, 1] },
    { "id": "KeyD", "label": "D", "rect": [2, 1, 1, 1], "matrix": [1, 2] }
  ],
  "size": [3, 2]
}
```

Add a `README.md` (rule 10), then the three [registration lines](#register).

## With a vendor DLL

[`crates/provider-wooting`](../crates/provider-wooting/README.md) is the example. The crate has `Cargo.toml` (`led-core`, `libloading`, `sha2`), `README.md`, `layouts/`, and in `src/` the declarations of the DLL, the loading and the provider.

`ProviderFactory`, beside `id`, `name`, `matrix_size` and `usb_matches`:

- `load(lib, _)`: with `lib` as `None`, return `ProviderError::NotInstalled`, and the app offers the install. Else check that the file has the SHA-256 `lib.sha256`, then load it.
- `library_override`: a DLL of your own while you develop, named by an environment variable (Wooting's is `LAMPKEY_WOOTING_DLL`).

`Provider` drives the boards. All calls come from one thread.

| Method | What it does |
|---|---|
| `devices` | Lists the boards, each with its layout and how sure you are of it. |
| `matrix` | The matrix size of a board, for a plain grid when no file has its layout. |
| `refused` | Boards you leave alone, with why: an unknown firmware, where the DLL tells it. |
| `write_frame` | One colour for each key of the layout, in its order. `Disconnected` when the board is gone. |
| `write_still` | Optional. A frame that will stay. |
| `forget_sent` | The PC woke from sleep. If you skip unchanged frames, forget the last one. |
| `rescan` | A board was plugged in or out. |
| `restore` | Gives one board its own light back. |
| `release` | Gives every board its own light back and lets go of the DLL. Do it in `Drop` too. |

Rules 2 to 4, 9 and 10 [above](#rules-for-your-code) hold here too.

Add the DLL to [`catalog/catalog.json`](../catalog/catalog.json), as [catalog/README.md](../catalog/README.md) says: `id` is your factory's id, `match` is equal to `usb_matches`, and the artifact is a zip over HTTPS with its size and both hashes (`"kind": "download"`). The owner signs the catalog after the merge; your pull request passes without a signature. Never commit the DLL.

Register the crate with the [three lines](#register).

## Layouts

One JSON file for each model and variant: `layouts/acme/<model>-<ansi|iso|jis|ansi-split|iso-split>.json`. The sample above shows the format.

- `id` is the folder and file name. `model` begins with the brand's name. The files of one `model` are the choices the user gets.
- `variant`: `ANSI`, `ISO`, `JIS`, `ANSI_SPLIT` or `ISO_SPLIT`.
- Each key has an `id` from `KeyId`, a `label`, a `rect` `[x, y, width, height]` in key widths, and the `matrix` cell `[row, column]` that lights it. `size` is the whole board.
- `verified` stays `false` until someone has run the layout check of keyboard setup on the real board.
- A space bar with several lights: see [SPACE-LEDS.md](SPACE-LEDS.md).

`cargo xtask layouts` draws every board to `target/layouts.html`. It fails on errors (two keys on one cell, a key outside the board) and lists what looks odd. If something odd is right, give the reason in `known_oddities`.

## Test

```
cargo test -p brands -p provider-acme
```

The first run adds your crate to `Cargo.lock`; commit it.

- `-p brands` is the [contract](../crates/brands/tests/contract.rs) of every brand: your folder is registered, ids and USB ids are yours alone, layouts load and fit `matrix_size`, and either the catalog has your USB ids or your crate loads without a DLL and opens the ids of `usb_matches`.
- `hid_rules`, in your crate, is for HID. You give it `take`, which treats a report as your board would, `sets_mode`, and your keyboard three ways: known, with an unknown firmware, and with another light. It checks that nothing is written before the board is known or to an unknown firmware, that the mode is not set with every frame, that the board gets its own light back, also after it was unplugged while lit, unless another light was chosen meanwhile, and that the same frame looks the same after a restore, a failed report, a replug and a system sleep. For a board that answers by feature report, your question and an earlier answer come before the new one. It cannot check the time limits, the interface or your protocol.
- Test your packet bytes against what you saw the board take.
- A DLL brand tests what needs no DLL: its model table and how a frame fills a buffer.

## Try it on the board

Quit Lampkey first.

```
cargo run -p brands --example hw -- acme-hid
```

It lists the boards, asks before it lights anything, shows red, green and blue, lights one key at a time by name, and gives the board its own light back. Let it finish: Ctrl+C leaves the light as it is. A DLL brand needs the variable of `library_override` set. "No keyboard to light"? If it found your id but could not open or greet the board, the lines above say why, such as a HID interface of another shape. If they say nothing, check the ids.

Then `cargo run -p lampkey`, and check by hand: unplug and plug in while lit, sleep the PC and wake it, lock and unlock, quit. With the setting "When Lampkey closes" on "Keyboard's own light" (the default), the board must show its own light after quit.

## Known limits

- Nothing is sent while the picture stands still. A board that needs keep-alive packets does not work yet.
- All keyboards are written from one thread. A slow board slows the others.
- USB only, and only by the ids you list. A wireless receiver has its own id: list it only if you tried it. Bluetooth is not seen.
- A board that missed a time limit is left alone until it is plugged in again, also if the PC caused it by waking slowly.
- Two boards of one model with no serial number can swap places after a replug. If they save your mode and were unplugged while lit, they can swap their own lights.
- A board with one light for all keys cannot say so: the window draws each key in its colour.
- A board that saves your mode loses its own light, and gets your default, after a crash, a kill or a power cut while it was lit, after a quit that left the light on and after a quit while it was unplugged. So does one with no serial number that comes back in another port.

## What the pull request says

- The brand, each model and layout, and the firmware versions you tried.
- What you did on the board: the `hw` run with every key in its place, own light back, unplug, sleep, quit. And what you did not try.
- Where the protocol comes from.
- HID: which commands save to flash, and when each is sent.
- DLL: the SDK's licence and download address.
