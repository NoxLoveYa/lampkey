# Contributing to Lampkey

## Report a bug or propose something

There is a form for [a bug](https://github.com/NoxLoveYa/lampkey/issues/new?template=bug.yml) and one for [an idea](https://github.com/NoxLoveYa/lampkey/issues/new?template=idea.yml). The logs are `daemon.log` and `gui.log` in `%LOCALAPPDATA%\lampkey\logs` (`led-setter` in place of `lampkey` on an old install). Issues are public: do not post serial numbers.

For anything larger than a small fix, open an issue before you write code.

To help with a keyboard Lampkey does not support, without writing code, use the [Test my keyboard](https://github.com/NoxLoveYa/lampkey/issues/new?template=test-my-keyboard.yml) form. To share a preset, see [presets/README.md](presets/README.md). For switch colour data, see [switches/README.md](switches/README.md).

## Build and run

You need Windows, and Rust 1.95 or newer.

```
cargo run -p lampkey
cargo build --release -p lampkey
```

Quit a running Lampkey first (tray icon, Quit): only one runs at a time. The design and the code layout are in [docs/DESIGN.md](docs/DESIGN.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Checks

[CI](.github/workflows/ci.yml) runs these on Windows:

```
cargo fmt --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --all-targets --features brands/untested-boards --locked -- -D warnings
cargo test -p brands --features untested-boards --locked --no-fail-fast
cargo check -p daemon --all-targets --locked
cargo build --release --locked -p lampkey
./scripts/untested-boards.ps1 -Exe target/release/lampkey.exe
./scripts/third-party.ps1 -Check
```

The last one needs `cargo install cargo-about --locked --version 0.9.3 --features cli`. After a change to the dependencies, run it without `-Check` and commit `THIRD-PARTY.md`. CI also fails a program over 25 MB, and builds the installer.

A Linux job checks that the code still compiles there, without the installer's window, runs the tests of the portable crates, and checks the presets, switches and layouts (`cargo xtask presets check`, `cargo xtask switches check`, `cargo xtask layouts`).

## Pull requests

- One change per pull request.
- Commit `Cargo.lock` when it changes.
- Leave `presets/index.json` and `switches/index.json` out: CI writes them after the merge.

## Add a keyboard brand

A brand is one crate and its layout files, `crates/provider-<brand>`, and a few lines that register it. There are two kinds:

- **Over HID, with no DLL.** You write the reports. Lampkey opens the board, keeps the time limits and the safety rules, and gives the board its own light back.
- **With a vendor DLL.** You call the vendor's library. The app downloads it for the user, from an entry in the catalog.

[docs/ADDING-A-BRAND.md](docs/ADDING-A-BRAND.md) has both, with a full sample.

**A board nobody has tried is in no release.** Its crate can be merged behind the cargo feature `untested-boards` (see [Untried boards](docs/ADDING-A-BRAND.md#untried-boards)). Without a board, ask in the issue for someone who has one.

## Licence

Lampkey is licensed under [Apache 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), and contributions are accepted under both. If you copy declarations from a vendor's header, that file keeps the header's licence, as [`ffi.rs`](crates/provider-wooting/src/ffi.rs) does (MPL-2.0); say so in your crate's `license` field. Do not commit the vendor's library.
