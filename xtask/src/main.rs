//! Repo tasks. `cargo xtask <task>`; the alias is in `.cargo/config.toml`.
//!
//! - `catalog-keygen <dir>`: make a catalog signing key pair (`catalog/README.md`, "Key ceremony").
//! - `catalog-sign [--bump] [--check-artifacts] [--key-file <file>]`: sign `catalog/catalog.json`.
//! - `catalog-verify`: check `catalog/catalog.json` against its `.minisig` and the key compiled into the app.
//! - `presets check|index [options]`: validate `presets/` and regenerate `presets/index.json`.
//! - `site`: build the effects as WebAssembly and gather layouts and presets into `site/gen/` for the project site.

mod catalog_task;
mod presets_task;
mod site_task;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("presets") {
        return presets_task::run(&args[1..]);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["catalog-keygen", dir] => catalog_task::keygen(dir),
        ["catalog-sign", flags @ ..] => catalog_task::sign(flags),
        ["catalog-verify"] => catalog_task::verify(),
        ["site"] => site_task::run(),
        _ => Err(
            "usage: cargo xtask catalog-keygen <dir> | catalog-sign [--bump] [--check-artifacts] [--key-file <file>] | catalog-verify | presets <check|index> [options] | site"
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}
