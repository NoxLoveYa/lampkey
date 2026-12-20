//! Repo tasks. `cargo xtask <task>`; the alias is in `.cargo/config.toml`.
//!
//! - `catalog-keygen <dir>`: make a catalog signing key pair (`catalog/README.md`, "Key ceremony").
//! - `catalog-sign [--bump] [--check-artifacts] [--key-file <file>]`: sign `catalog/catalog.json`.
//! - `catalog-verify`: check `catalog/catalog.json` against its `.minisig` and the key compiled into the app.

mod catalog_task;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["catalog-keygen", dir] => catalog_task::keygen(dir),
        ["catalog-sign", flags @ ..] => catalog_task::sign(flags),
        ["catalog-verify"] => catalog_task::verify(),
        _ => Err(
            "usage: cargo xtask catalog-keygen <dir> | catalog-sign [--bump] [--check-artifacts] [--key-file <file>] | catalog-verify"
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
