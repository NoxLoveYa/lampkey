//! A shared preset passes the flash limit of the shipped ones (`effects`, `no_preset_flashes`) before anyone is asked
//! to approve it: a stranger's preset must not flash a keyboard in a way that can trigger seizures.

use std::{path::Path, process::Command};

/// Runs the test on `file` alone. `Some` says where it flashes too fast.
pub fn flashes(file: &Path) -> Result<Option<String>, String> {
    let file = file
        .canonicalize()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .current_dir(crate::site_task::root())
        .args([
            "test",
            "--locked",
            "-p",
            "effects",
            "--lib",
            "no_preset_flashes",
        ])
        .env("LAMPKEY_PRESET_FILE", file)
        .output()
        .map_err(|e| format!("cargo test: {e}"))?;
    let said = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    verdict(out.status.success(), &said)
}

/// Reads the test's output. A run that did not run the one test, or failed for another reason, is an error.
fn verdict(success: bool, output: &str) -> Result<Option<String>, String> {
    if success && output.contains("1 passed") {
        return Ok(None);
    }
    match output.split_once("strobes: ") {
        Some((_, list)) if !success => {
            let end = list.find("\n]").map_or(list.len(), |i| i + 2);
            Ok(Some(list[..end].to_owned()))
        }
        _ => Err(format!("the flash test did not run:\n{output}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_run_of_the_test_is_a_verdict() {
        assert_eq!(verdict(true, "test result: ok. 1 passed"), Ok(None));
        assert!(verdict(true, "test result: ok. 0 passed").is_err());
        assert!(verdict(false, "error: could not compile").is_err());
        let failed = "panicked:\nstrobes: [\n    \"preset.json: 9 a second\",\n]\nnote: run with";
        assert_eq!(
            verdict(false, failed),
            Ok(Some("[\n    \"preset.json: 9 a second\",\n]".into()))
        );
    }
}
