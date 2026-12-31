//! Repo tasks. `cargo xtask <task>`; the alias is in `.cargo/config.toml`.
//!
//! - `catalog-keygen <dir>`: make a catalog signing key pair (`catalog/README.md`, "Key ceremony").
//! - `catalog-sign [--bump] [--check-artifacts] [--key-file <file>]`: sign `catalog/catalog.json`.
//! - `catalog-verify`: check `catalog/catalog.json` against its `.minisig` and the key compiled into the app.
//! - `release-keygen <dir>`, `release-sign <SHA256SUMS> [--key-file <file>]`: the key of the releases, and the signature the
//!   app wants before it updates itself (docs/ARCHITECTURE.md, "Self-update").
//! - `presets check|index [options]`: validate `presets/` and regenerate `presets/index.json`.
//! - `share check|approve [options]`: the bot that checks and publishes a preset shared through an issue (`share_task`).
//! - `layouts [--out <file>] [<file or folder>...]`: check the keyboard layouts and draw them on one page (`layouts_task`).
//! - `fx-lab`: write `mockup/fx-lab/index.html`, the page to judge the presets with scenes.
//! - `site`: build the effects as WebAssembly and gather layouts and presets into `site/gen/` for the project site.
//! - `switches check|index [options]`: check the `switches/` files, and write `switches/index.json` (`switches/README.md`).

mod catalog_task;
mod folder;
mod fx_lab_task;
mod index_bot;
mod layer_roles;
mod layouts_task;
mod presets_task;
mod release_task;
mod share_task;
mod site_data;
mod site_pages;
mod site_task;
mod switches_task;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((task, rest)) if task == "presets" => presets_task::run(rest).map_err(Into::into),
        Some((task, rest)) if task == "switches" => switches_task::run(rest).map_err(Into::into),
        Some((task, rest)) if task == "share" => share_task::run(rest).map_err(Into::into),
        Some((task, rest)) if task == "layouts" => layouts_task::run(rest),
        _ => {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            match args.as_slice() {
                ["catalog-keygen", dir] => catalog_task::keygen(dir),
                ["catalog-sign", flags @ ..] => catalog_task::sign(flags),
                ["catalog-verify"] => catalog_task::verify(),
                ["release-keygen", dir] => release_task::keygen(dir),
                ["release-sign", file] => release_task::sign(file, None),
                ["release-sign", file, "--key-file", key] => release_task::sign(file, Some(key)),
                ["site"] => site_task::run(),
                ["fx-lab"] => fx_lab_task::run(),
                _ => Err(
                    "usage: cargo xtask catalog-keygen <dir> | catalog-sign [--bump] [--check-artifacts] [--key-file <file>] | catalog-verify | release-keygen <dir> | release-sign <SHA256SUMS> [--key-file <file>] | presets <check|index> [options] | share <check|approve> [options] | switches <check|index> [options] | layouts [--out <file>] [<file or folder>...] | site | fx-lab"
                        .into(),
                ),
            }
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}
