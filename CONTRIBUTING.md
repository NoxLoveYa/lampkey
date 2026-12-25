# Adding a keyboard brand

led-setter works with Wooting keyboards, and support for one QwertyKey board is waiting to be confirmed on hardware. This page is for developers who want to add another brand. You are welcome to open an issue before you write code: say which keyboard, which SDK or protocol you have in mind, and whether you own the board.

## How much work it is

You write one crate (a provider and its layouts) and add it to the app; a keyboard with a vendor SDK also gets the SDK listed in the catalog. [`crates/provider-wooting`](crates/provider-wooting/README.md) is the model to copy for an SDK, about 1,200 lines of Rust without its tests, plus the layout files. [`crates/provider-qwertykey`](crates/provider-qwertykey/README.md) is the model for a keyboard driven over HID.

It is harder than that in two places.

**Where the code that drives it comes from.** A vendor DLL is loaded from a file: the one `library_override()` names, or the one the app installed from the catalog. The app installs one file, taken from a zip download (`"kind": "download"`). A library that comes with the vendor's own software (`"kind": "system"` in the architecture notes) is not built yet; open an issue first. A keyboard driven directly over HID needs none: `needs_library` returns false, `load_builtin` makes the provider, and there is no catalog entry.

**A protocol nobody could try.** When nobody who writes the code owns the board, the provider gives the app's keyboard test what it asks ([`test_board.rs`](crates/core/src/test_board.rs)): its profile is not written until a user has answered what the keyboard shows, and the test ends in a report to send back. Write only what cannot damage the keyboard, and let nothing else be sent.

**Some code outside the provider still assumes Wooting:**

- [`crates/gui/src/reference_layout.rs`](crates/gui/src/reference_layout.rs) asks each provider crate in turn for a layout; add yours. The app draws presets and key mappings from it. [`xtask/src/presets_task/layouts.rs`](xtask/src/presets_task/layouts.rs), which checks presets, still knows `provider_wooting` (and generic grids) only.
- [`xtask/src/site_task.rs`](xtask/src/site_task.rs), [`xtask/src/fx_lab_task.rs`](xtask/src/fx_lab_task.rs) and [`index-bot.yml`](.github/workflows/index-bot.yml) point at `crates/provider-wooting/layouts`.
- [`crates/gui/src/app/presets/card.rs`](crates/gui/src/app/presets/card.rs) removes "Wooting " from model names.
- The licence text in [`crates/gui/ui/settings/state.slint`](crates/gui/ui/settings/state.slint) names the Wooting SDK. Add yours.

Every key also needs a name from `KeyId` in [`crates/core/src/key.rs`](crates/core/src/key.rs). A key that is not there has to be added to `core`.

## What a provider does

The two traits are in [`crates/core/src/provider.rs`](crates/core/src/provider.rs). Read their comments; where [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#6-providers) shows other signatures, the code is right.

`ProviderFactory` describes your provider before anything is loaded:

- `id`: the same id as in the catalog.
- `usb_matches`: the USB ids of your boards. The daemon starts the provider when one is plugged in. Keep them equal to the catalog's `match`.
- `load`: check the file's SHA-256, then load the library.
- With no library: `needs_library` and `load_builtin`, and `virtual_usb` for a stand-in keyboard in debug builds.
- Optional: `library_override` (a local DLL while you develop), `base_usb` (one board with several product ids), `key_interface` (a HID interface of the vendor that reports the keys down).

`Provider` drives the boards: `devices`, `layout`, `layout_choices`, `write_frame`, `write_still`, `rescan`, `restore` and `release`.

- A frame has one colour per key, in the order of the layout's `keys`.
- Return `ProviderError::Disconnected` when a board is unplugged.
- `restore` and `release` give the lighting back to the keyboard. The daemon unloads a provider by dropping it, so release in `Drop` too.
- For a model you do not know, offer a generic grid (`Layout::generic_grid`).

## Files

Add `crates/provider-<brand>/` with `Cargo.toml`, `src/`, `layouts/`, `examples/hw.rs` and a `README.md` that says what you confirmed on hardware.

Then touch:

- [`Cargo.toml`](Cargo.toml) (`[workspace.dependencies]`) and [`app/Cargo.toml`](app/Cargo.toml).
- [`app/src/main.rs`](app/src/main.rs): add your `factory()` to `FACTORIES`.
- For a vendor SDK, [`catalog/catalog.json`](catalog/catalog.json): the format is in [catalog/README.md](catalog/README.md). The file is signed with the owner's key, so the test `the_embedded_catalog_parses_and_is_signed_by_the_compiled_in_key` fails on your pull request. That is expected; say so in the pull request.
- `THIRD-PARTY.md` if you add dependencies: run `scripts/third-party.ps1` (needs `cargo install cargo-about --locked --version 0.9.3 --features cli`).

## Layouts

One JSON file per model and variant (ANSI, ISO, JIS, split space bar), for example [`60he-ansi.json`](crates/provider-wooting/layouts/wooting/60he-ansi.json). Each key has an `id`, a `label`, a `rect` in key units and the `matrix` cell (row, column) that lights it. The layout's `id` looks like `<brand>/<model>-<variant>`, in lower case letters, digits and hyphens. Leave `verified` at `false` until someone has run the layout check on the real board.

[`src/models.rs`](crates/provider-wooting/src/models.rs) lists the files built into the crate, and its tests check them. [`layouts/generate.py`](crates/provider-wooting/layouts/generate.py) made the Wooting files; it only knows Wooting, so write yours by hand or with your own script.

## Try it

You need Windows and Rust 1.95 or newer.

With the keyboard, write a small `examples/hw.rs` like [Wooting's](crates/provider-wooting/examples/hw.rs) and run `cargo run -p provider-<brand> --example hw`. For the whole app, quit any running led-setter, then `cargo run -p led-setter`.

Without the keyboard, you can test everything that does not call the SDK: the model table, the layouts, the frame-to-buffer code. The Wooting tests do this. The daemon has its own fake provider for its tests ([`fake.rs`](crates/daemon/src/engine/fake.rs)).

## Checks

[CI](.github/workflows/ci.yml) runs these on Windows:

```
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
cargo check -p daemon --all-targets --locked
cargo build --release --locked
./scripts/third-party.ps1 -Check
```

It also checks the size of the program and builds the installer. A Linux job runs `cargo check --workspace --locked`, so your crate has to compile there too, plus some tests and the preset and switch checks. Commit the updated `Cargo.lock`.

## Licence

led-setter is licensed under [Apache 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), and contributions are accepted under both. If you copy declarations from a vendor's header, that file keeps the header's licence, as [`ffi.rs`](crates/provider-wooting/src/ffi.rs) does (MPL-2.0); say so in your crate's `license` field. Do not commit the vendor's library.
