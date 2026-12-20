//! Repo tasks: `cargo xtask presets check|index` (more at M3: sign-catalog, size check, release packaging).

mod presets_task;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("presets") => presets_task::run(&args[1..]),
        _ => {
            eprintln!("usage: cargo xtask presets <check|index> [options]");
            ExitCode::from(2)
        }
    }
}
