//! `cargo xtask switches check|index`: the CI side of the switch list (`docs/SWITCHES.md` A4.2).
//!
//! ```text
//! cargo xtask switches check [--dir switches]
//! cargo xtask switches index [--dir switches] [--check] [--commit SHA] [--generated TIMESTAMP]
//! ```
//!
//! `check` prints one `switches/<path>: <reason>` line per problem and exits 1 on any; the index must
//! parse, but a stale one is only a warning: contributors send a file from the app's Export and never
//! need Rust, and the bot rewrites the index on `main` after the merge. `index` checks the files, then
//! rewrites `index.json` only when its switches changed; `--check` writes nothing and exits 1 when the
//! file is out of date (release builds run it, since the app embeds the index).

mod check;
mod index;

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use led_core::{switch_index::Index, switches::SwitchFile};

const USAGE: &str = "usage: cargo xtask switches check [--dir DIR]\n       cargo xtask switches index [--dir DIR] [--check] [--commit SHA] [--generated TIMESTAMP]";
const STALE: &str = "switches/index.json is out of date: run `cargo xtask switches index`";

#[derive(Default)]
struct Options {
    dir: Option<PathBuf>,
    check_only: bool,
    commit: Option<String>,
    generated: Option<String>,
}

pub fn run(args: &[&str]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    if !matches!(*command, "check" | "index") {
        return Err(USAGE.into());
    }
    let options = parse_options(rest)?;
    let dir = options
        .dir
        .clone()
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../switches"));
    let files = checked_files(&dir)?;
    if *command == "check" {
        match check_index_file(&dir, &files) {
            Ok(()) => println!("switches: {} files ok, index up to date", files.len()),
            Err(e) if e == STALE => {
                println!("::warning::{STALE} (the bot does it after the merge)");
                println!("switches: {} files ok, index stale", files.len());
            }
            Err(e) => return Err(e),
        }
        Ok(())
    } else {
        write_index(&dir, &options, &files)
    }
}

fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        let mut value = || {
            args.next()
                .map(|v| (*v).to_owned())
                .ok_or(format!("{arg} needs a value\n{USAGE}"))
        };
        match arg {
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
fn checked_files(dir: &Path) -> Result<Vec<SwitchFile>, String> {
    let (good, problems) = check::check(&check::load(dir)?);
    if problems.is_empty() {
        return Ok(good);
    }
    for p in &problems {
        eprintln!("switches/{}: {}", p.path, p.reason);
    }
    Err(format!("switches: {} problem(s)", problems.len()))
}

/// `None` when there is no index file yet.
fn read_index(dir: &Path) -> Option<Result<Index, String>> {
    let text = std::fs::read_to_string(dir.join("index.json")).ok()?;
    Some(Index::parse(&text).map_err(|e| e.to_string()))
}

/// The index file must parse and list exactly these files' switches.
fn check_index_file(dir: &Path, files: &[SwitchFile]) -> Result<(), String> {
    let old = read_index(dir).ok_or(STALE)?;
    let old = old.map_err(|e| format!("switches/index.json: {e}"))?;
    let new = Index::new(String::new(), String::new(), index::build(files)?);
    if old.same_switches(&new) {
        Ok(())
    } else {
        Err(STALE.into())
    }
}

fn write_index(dir: &Path, options: &Options, files: &[SwitchFile]) -> Result<(), String> {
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
        println!("switches/index.json is up to date ({count} switches)");
        return Ok(());
    };
    if options.check_only {
        return Err(STALE.into());
    }
    new.validate()
        .map_err(|e| format!("the new index is invalid: {e}"))?;
    let mut json = new.to_json().map_err(|e| e.to_string())?;
    json.push('\n');
    std::fs::write(dir.join("index.json"), json)
        .map_err(|e| format!("switches/index.json: {e}"))?;
    println!("switches/index.json written ({count} switches)");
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

    use led_core::switches::{SWITCH_FILE_LIMIT, builtin::BUILTIN_INDEX_JSON, builtin_index};

    use super::*;

    const JADE: &str = r#"{
  "schema": 1,
  "id": "gateron/magnetic-jade",
  "name": "Magnetic Jade",
  "maker": "Gateron",
  "housing": "PC top, nylon bottom (turquoise)",
  "calibrations": []
}
"#;
    const CALIBRATED: &str = r#"{
  "schema": 1, "id": "geon/raw-he", "name": "Raw HE", "maker": "Geon", "housing": "",
  "calibrations": [
    { "author": "a", "gains": [1.0, 0.78, 0.76], "how": "eye-3x3",
      "board": "wooting/60he-ansi", "date": "2026-12-21" }
  ]
}
"#;

    /// The real `switches/` folder.
    fn repo_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../switches")
    }

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let to = tmp.path().join(path);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, text).unwrap();
        }
        tmp
    }

    fn fixed(commit: &str) -> Options {
        Options {
            commit: Some(commit.into()),
            generated: Some("2026-12-20T10:12:00Z".into()),
            ..Options::default()
        }
    }

    /// The reasons of every problem in a folder holding one file at `path`.
    fn reasons(path: &str, text: &str) -> Vec<String> {
        let (_, problems) = check::check(&[check::SourceFile {
            path: path.into(),
            bytes: text.as_bytes().to_vec(),
        }]);
        problems.into_iter().map(|p| p.reason).collect()
    }

    #[test]
    fn the_switches_folder_passes_and_its_index_is_current() {
        let dir = repo_dir();
        let files = checked_files(&dir).unwrap();
        assert!(files.iter().any(|f| f.id == "gateron/magnetic-jade"));
        check_index_file(&dir, &files).unwrap();
        run(&["check"]).unwrap();
        run(&["index", "--check"]).unwrap();
    }

    #[test]
    fn the_embedded_list_is_the_file() {
        let text = fs::read_to_string(repo_dir().join("index.json")).unwrap();
        assert_eq!(
            BUILTIN_INDEX_JSON.replace("\r\n", "\n"),
            text.replace("\r\n", "\n")
        );
        assert_eq!(builtin_index(), Index::parse(&text).unwrap());
    }

    #[test]
    fn bad_files_are_named() {
        let too_large = JADE.replace(
            "\"calibrations\"",
            &format!(
                "\"housing2\": \"{}\", \"calibrations\"",
                "x".repeat(SWITCH_FILE_LIMIT)
            ),
        );
        assert!(
            reasons("gateron/magnetic-jade.json", &too_large)[0]
                .contains("over the 8192 byte limit")
        );

        for path in [
            "magnetic-jade.json",
            "gateron/jade/pro.json",
            "Gateron/jade.json",
            "gateron/jade.txt",
        ] {
            assert!(
                reasons(path, JADE)[0].starts_with("a switch goes in <maker>/<slug>.json"),
                "{path}"
            );
        }
        assert!(reasons("gateron/jade.json", JADE)[0].contains("they must match"));
        assert!(
            reasons(
                "gateron/magnetic-jade.json",
                &JADE.replace("gateron/magnetic-jade", "Gateron")
            )[0]
            .starts_with("`id` must look like maker/slug")
        );
        let bad_gains = CALIBRATED.replace("[1.0, 0.78, 0.76]", "[0.9, 0.78, 0.76]");
        assert!(reasons("geon/raw-he.json", &bad_gains)[0].starts_with("gains must be"));
        assert!(
            reasons("geon/raw-he.json", "{ not json")[0].starts_with("not a valid switch file")
        );
        assert_eq!(
            reasons("geon/raw-he.json", CALIBRATED),
            Vec::<String>::new()
        );

        // Every problem of the folder is counted, and the root files are not switches.
        let tmp = folder(&[
            ("gateron/magnetic-jade.json", JADE),
            ("gateron/broken.json", "{"),
            ("notes.json", "{}"),
            ("README.md", "x"),
            ("LICENSE", "x"),
            (".gitattributes", "x"),
        ]);
        assert_eq!(
            checked_files(tmp.path()).unwrap_err(),
            "switches: 2 problem(s)"
        );
        assert!(run(&["check", "--dir", tmp.path().to_str().unwrap()]).is_err());
    }

    #[test]
    fn a_stale_or_missing_index_only_warns_and_a_broken_one_fails_the_check() {
        let tmp = folder(&[("gateron/magnetic-jade.json", JADE)]);
        let dir = tmp.path();
        let args = ["check", "--dir", dir.to_str().unwrap()];
        run(&args).expect("missing: the bot writes it");

        write_index(dir, &fixed(&"a".repeat(40)), &checked_files(dir).unwrap()).unwrap();
        run(&args).unwrap();

        // A new calibration changes the entry: the index is stale until `index` runs, which a
        // contributor's PR need not do; `index --check` (release) still refuses it.
        fs::create_dir_all(dir.join("geon")).unwrap();
        fs::write(dir.join("geon/raw-he.json"), CALIBRATED).unwrap();
        run(&args).expect("stale only warns");
        assert_eq!(
            run(&["index", "--check", "--dir", dir.to_str().unwrap()]).unwrap_err(),
            STALE
        );

        fs::write(dir.join("index.json"), "{}").unwrap();
        assert!(run(&args).unwrap_err().starts_with("switches/index.json:"));
    }

    #[test]
    fn index_twice_gives_identical_bytes_and_check_mode_sees_stale() {
        let tmp = folder(&[("gateron/magnetic-jade.json", JADE)]);
        let dir = tmp.path();
        let files = checked_files(dir).unwrap();
        let index_path = dir.join("index.json");

        let stale = Options {
            check_only: true,
            ..Options::default()
        };
        assert_eq!(write_index(dir, &stale, &files).unwrap_err(), STALE);
        assert!(!index_path.exists(), "--check writes nothing");

        write_index(dir, &fixed(&"a".repeat(40)), &files).unwrap();
        let first = fs::read(&index_path).unwrap();
        write_index(dir, &fixed(&"b".repeat(40)), &files).unwrap();
        assert_eq!(fs::read(&index_path).unwrap(), first, "no change, no write");
        assert!(first.ends_with(b"}\n"));
        write_index(dir, &stale, &files).unwrap();

        fs::create_dir_all(dir.join("geon")).unwrap();
        fs::write(dir.join("geon/raw-he.json"), CALIBRATED).unwrap();
        write_index(dir, &fixed(&"c".repeat(40)), &checked_files(dir).unwrap()).unwrap();
        let index = Index::parse(&fs::read_to_string(&index_path).unwrap()).unwrap();
        assert_eq!(index.commit, "c".repeat(40));
        let ids: Vec<_> = index.switches.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["gateron/magnetic-jade", "geon/raw-he"]);
        let raw = index.find("geon/raw-he").unwrap();
        assert_eq!((raw.gains, raw.n), (Some([1.0, 0.78, 0.76]), 1));
    }
}
