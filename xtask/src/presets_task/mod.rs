//! `cargo xtask presets check|index`: the CI side of the preset system (`docs/PRESETS.md` §3).
//!
//! ```text
//! cargo xtask presets check [--dir presets]
//! cargo xtask presets index [--dir presets] [--check] [--commit SHA] [--generated TIMESTAMP]
//! ```
//!
//! `check` prints one `presets/<path>: <reason>` line per problem and exits 1 on any. `index`
//! checks first, then rewrites `index.json` only when its presets changed; `--check` writes
//! nothing and exits 1 when the file is out of date.

mod check;
mod frame;
mod index;
mod layouts;
mod source;

use std::{
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::{SystemTime, UNIX_EPOCH},
};

use led_core::preset_index::Index;

use check::Checked;

const USAGE: &str = "usage: cargo xtask presets check [--dir DIR]\n       cargo xtask presets index [--dir DIR] [--check] [--commit SHA] [--generated TIMESTAMP]";

#[derive(Default)]
struct Options {
    dir: Option<PathBuf>,
    check_only: bool,
    commit: Option<String>,
    generated: Option<String>,
}

pub fn run(args: &[String]) -> ExitCode {
    match try_run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn try_run(args: &[String]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    let options = parse_options(rest)?;
    let dir = options
        .dir
        .clone()
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../presets"));
    match command.as_str() {
        "check" => {
            let files = checked_files(&dir)?;
            check_index_file(&dir)?;
            println!("presets: {} files ok", files.len());
            Ok(())
        }
        "index" => write_index(&dir, &options, &checked_files(&dir)?),
        _ => Err(USAGE.into()),
    }
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .cloned()
                .ok_or(format!("{arg} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--dir" => options.dir = Some(value()?.into()),
            "--commit" => options.commit = Some(value()?),
            "--generated" => options.generated = Some(value()?),
            "--check" => options.check_only = true,
            _ => return Err(format!("unknown option {arg}\n{USAGE}")),
        }
    }
    Ok(options)
}

/// Loads and checks the folder; every problem is printed, and any is an error.
fn checked_files(dir: &Path) -> Result<Vec<Checked>, String> {
    let files = source::load(dir)?;
    let builtin = led_core::preset::builtin();
    let (good, problems) = check::check(&files, &builtin);
    if problems.is_empty() {
        return Ok(good);
    }
    for p in &problems {
        match p.path.as_str() {
            "" => eprintln!("presets: {}", p.reason),
            path => eprintln!("presets/{path}: {}", p.reason),
        }
    }
    Err(format!("presets: {} problem(s)", problems.len()))
}

/// `index.json` is written by CI; a hand edit that breaks it breaks the app's list.
fn check_index_file(dir: &Path) -> Result<(), String> {
    match read_index(dir) {
        Some(Err(e)) => Err(format!("presets/index.json: {e}")),
        _ => Ok(()),
    }
}

/// `None` when there is no index file yet.
fn read_index(dir: &Path) -> Option<Result<Index, String>> {
    let text = std::fs::read_to_string(dir.join("index.json")).ok()?;
    Some(Index::parse(&text).map_err(|e| e.to_string()))
}

fn write_index(dir: &Path, options: &Options, files: &[Checked]) -> Result<(), String> {
    let old = read_index(dir).and_then(Result::ok);
    let entries = index::build(files)?;
    let count = entries.len();
    let stamp = || {
        if options.check_only {
            return Ok(("1970-01-01T00:00:00Z".into(), "0".repeat(40))); // never written
        }
        let generated = match &options.generated {
            Some(g) => g.clone(),
            None => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|e| e.to_string())?;
                index::utc_timestamp(now.as_secs())
            }
        };
        let commit = match &options.commit {
            Some(c) => c.clone(),
            None => git_head(dir)?,
        };
        Ok((generated, commit))
    };
    let Some(new) = index::merge(entries, old.as_ref(), stamp)? else {
        println!("presets/index.json is up to date ({count} presets)");
        return Ok(());
    };
    new.validate()
        .map_err(|e| format!("the new index is invalid: {e}"))?;
    if options.check_only {
        return Err("presets/index.json is out of date: run `cargo xtask presets index`".into());
    }
    let mut json = new.to_json().map_err(|e| e.to_string())?;
    json.push('\n');
    std::fs::write(dir.join("index.json"), json).map_err(|e| format!("presets/index.json: {e}"))?;
    println!("presets/index.json written ({count} presets)");
    Ok(())
}

fn git_head(dir: &Path) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| format!("git: {e} (pass --commit SHA)"))?;
    if !out.status.success() {
        return Err("git rev-parse HEAD failed (pass --commit SHA)".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use led_core::preset::{Kind, builtin};

    use super::*;

    /// The real `presets/` folder.
    fn repo_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../presets")
    }

    /// A copy of the real folder to write into.
    fn copy_of_repo_dir() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for file in source::load(&repo_dir()).unwrap() {
            let to = tmp.path().join(&file.path);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, file.bytes).unwrap();
        }
        tmp
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn fixed(commit: &str) -> Options {
        Options {
            commit: Some(commit.into()),
            generated: Some("2026-12-20T10:12:00Z".into()),
            ..Options::default()
        }
    }

    #[test]
    fn the_presets_folder_passes_and_has_its_built_ins() {
        let files = checked_files(&repo_dir()).unwrap();
        for (id, json) in builtin() {
            let file = files
                .iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("{id} has no file"));
            assert_eq!(
                String::from_utf8_lossy(&file.bytes).replace("\r\n", "\n"),
                json.replace("\r\n", "\n")
            );
        }
        for kind in Kind::ALL {
            assert!(files.iter().any(|c| c.id.kind() == kind));
        }
        assert!(
            files
                .iter()
                .any(|c| c.preset.kind == Kind::Effect && c.preset.layout.is_some()),
            "a built-in Paint effect preset with a layout"
        );
    }

    #[test]
    fn a_bad_file_fails_the_check() {
        let tmp = copy_of_repo_dir();
        fs::write(tmp.path().join("effect/broken.json"), "{ not json").unwrap();
        fs::write(tmp.path().join("notes.json"), "{}").unwrap();
        let err = checked_files(tmp.path()).unwrap_err();
        assert_eq!(err, "presets: 2 problem(s)");
        let dir = tmp.path().to_str().unwrap();
        assert!(try_run(&args(&["check", "--dir", dir])).is_err());
    }

    #[test]
    fn a_broken_index_fails_the_check() {
        let tmp = copy_of_repo_dir();
        fs::write(tmp.path().join("index.json"), "{}").unwrap();
        let dir = tmp.path().to_str().unwrap();
        assert!(
            try_run(&args(&["check", "--dir", dir]))
                .unwrap_err()
                .starts_with("presets/index.json:")
        );
    }

    #[test]
    fn index_twice_gives_identical_bytes_and_check_mode_sees_stale() {
        let tmp = copy_of_repo_dir();
        let dir = tmp.path();
        let files = checked_files(dir).unwrap();
        let index_path = dir.join("index.json");
        let _ = fs::remove_file(&index_path);

        let stale = Options {
            check_only: true,
            ..Options::default()
        };
        assert!(
            write_index(dir, &stale, &files)
                .unwrap_err()
                .contains("out of date")
        );
        assert!(!index_path.exists(), "--check writes nothing");

        write_index(dir, &fixed(&"a".repeat(40)), &files).unwrap();
        let first = fs::read(&index_path).unwrap();
        write_index(dir, &fixed(&"b".repeat(40)), &files).unwrap();
        assert_eq!(fs::read(&index_path).unwrap(), first, "no change, no write");
        assert!(first.ends_with(b"}\n"));
        write_index(dir, &stale, &files).unwrap();

        let sunset = fs::read_to_string(dir.join("effect/sunset.json")).unwrap();
        fs::write(
            dir.join("effect/dusk.json"),
            sunset.replace("Sunset gradient", "Dusk"),
        )
        .unwrap();
        write_index(dir, &fixed(&"c".repeat(40)), &checked_files(dir).unwrap()).unwrap();
        assert_ne!(fs::read(&index_path).unwrap(), first);
        let index = Index::parse(&fs::read_to_string(&index_path).unwrap()).unwrap();
        assert_eq!(index.commit, "c".repeat(40));
        assert_eq!(index.presets.len(), builtin().len() + 1);
    }
}
