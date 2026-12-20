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

use std::path::Path;

use led_core::{switch_index::Index, switches::SwitchFile};

use crate::{
    folder,
    index_bot::{Options, PLACEHOLDER_COMMIT, PLACEHOLDER_TIME},
};

const USAGE: &str = "usage: cargo xtask switches check [--dir DIR]\n       cargo xtask switches index [--dir DIR] [--check] [--commit SHA] [--generated TIMESTAMP]";
const STALE: &str = "switches/index.json is out of date: run `cargo xtask switches index`";

pub fn run(args: &[String]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    if !matches!(command.as_str(), "check" | "index") {
        return Err(USAGE.into());
    }
    let options = Options::parse(rest, USAGE)?;
    let dir = options.dir_or("switches");
    let files = checked_files(&dir)?;
    if command == "check" {
        // The index the bot would write for these files must be one the app reads.
        let entries = index::build(&files)?;
        checked_json(&Index::new(
            PLACEHOLDER_TIME.into(),
            PLACEHOLDER_COMMIT.into(),
            entries,
        ))?;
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

/// Loads and checks the folder; every problem is printed, and any is an error.
fn checked_files(dir: &Path) -> Result<Vec<SwitchFile>, String> {
    let (good, problems) = check::check(&folder::load(dir, "switches")?);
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

/// The index as the file text (a newline at the end), after checking that the app reads the text back as the
/// same index: valid, under [`led_core::switch_index::INDEX_LIMIT`], no entry left out.
fn checked_json(index: &Index) -> Result<String, String> {
    index
        .validate()
        .map_err(|e| format!("the new index is invalid: {e}"))?;
    let mut json = index
        .to_json()
        .map_err(|e| format!("the new index cannot be written: {e}"))?;
    json.push('\n');
    let back = Index::parse(&json)
        .map_err(|e| format!("the new index would be refused by the app: {e}"))?;
    if back != *index {
        return Err("the new index does not read back as written".into());
    }
    Ok(json)
}

fn write_index(dir: &Path, options: &Options, files: &[SwitchFile]) -> Result<(), String> {
    let old = read_index(dir).and_then(Result::ok);
    let entries = index::build(files)?;
    let count = entries.len();
    let Some(new) = index::merge(entries, old.as_ref(), || options.stamp(dir))? else {
        println!("switches/index.json is up to date ({count} switches)");
        return Ok(());
    };
    // Before anything is written (and in `--check`): a text the app would refuse is an error.
    let json = checked_json(&new)?;
    if options.check_only {
        return Err(STALE.into());
    }
    std::fs::write(dir.join("index.json"), json)
        .map_err(|e| format!("switches/index.json: {e}"))?;
    println!("switches/index.json written ({count} switches)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use led_core::switches::SWITCH_FILE_LIMIT;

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

    fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let to = tmp.path().join(path);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, text).unwrap();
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

    /// The reasons of every problem in a folder holding one file at `path`.
    fn reasons(path: &str, text: &str) -> Vec<String> {
        let (_, problems) = check::check(&[folder::SourceFile {
            path: path.into(),
            bytes: text.as_bytes().to_vec(),
        }]);
        problems.into_iter().map(|p| p.reason).collect()
    }

    /// A pull request that leaves `index.json` alone (README §3) must pass `cargo test --workspace`: only the
    /// bot, on `main`, and the release build (`index --check`) need the index current.
    #[test]
    fn the_switches_folder_passes_and_its_index_parses() {
        let dir = repo_dir();
        let files = checked_files(&dir).unwrap();
        assert!(files.iter().any(|f| f.id == "gateron/magnetic-jade"));
        run(&args(&["check"])).unwrap();
        Index::parse(&fs::read_to_string(dir.join("index.json")).unwrap()).unwrap();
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
        let tmp = tree(&[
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
        assert!(run(&args(&["check", "--dir", tmp.path().to_str().unwrap()])).is_err());
    }

    #[test]
    fn the_maker_yours_is_reserved() {
        let yours = JADE.replace("gateron/magnetic-jade", "yours/magnetic-jade");
        assert_eq!(
            reasons("yours/magnetic-jade.json", &yours),
            ["the maker `yours` is reserved for files on your computer"]
        );
        let tmp = tree(&[("yours/magnetic-jade.json", &yours)]);
        assert_eq!(
            checked_files(tmp.path()).unwrap_err(),
            "switches: 1 problem(s)"
        );
        // Only the maker is reserved.
        let mine = JADE.replace("gateron/magnetic-jade", "gateron/yours");
        assert!(reasons("gateron/yours.json", &mine).is_empty());
    }

    #[test]
    fn a_stale_or_missing_index_only_warns_and_a_broken_one_fails_the_check() {
        let tmp = tree(&[("gateron/magnetic-jade.json", JADE)]);
        let dir = tmp.path();
        let dir_arg = dir.to_str().unwrap();
        let check = args(&["check", "--dir", dir_arg]);
        run(&check).expect("missing: the bot writes it");

        write_index(dir, &fixed(&"a".repeat(40)), &checked_files(dir).unwrap()).unwrap();
        run(&check).unwrap();

        // A new calibration changes the entry: the index is stale until `index` runs, which a
        // contributor's PR need not do; `index --check` (release) still refuses it.
        fs::create_dir_all(dir.join("geon")).unwrap();
        fs::write(dir.join("geon/raw-he.json"), CALIBRATED).unwrap();
        run(&check).expect("stale only warns");
        assert_eq!(
            run(&args(&["index", "--check", "--dir", dir_arg])).unwrap_err(),
            STALE
        );

        fs::write(dir.join("index.json"), "{}").unwrap();
        assert!(run(&check).unwrap_err().starts_with("switches/index.json:"));
    }

    #[test]
    fn an_index_the_app_would_refuse_fails_check_and_index() {
        // Every file is a valid switch; together their index is over the 256 KiB the app reads.
        let long = "x".repeat(64);
        let files: Vec<(String, String)> = (0..700)
            .map(|i| {
                let text = JADE
                    .replace("gateron/magnetic-jade", &format!("gateron/jade-{i}"))
                    .replace("PC top, nylon bottom (turquoise)", &long)
                    .replace("Magnetic Jade", &long)
                    .replace(
                        "\"housing\"",
                        &format!("\"wootility\": \"{long}\", \"housing\""),
                    );
                (format!("gateron/jade-{i}.json"), text)
            })
            .collect();
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let tmp = tree(&refs);
        let dir = tmp.path().to_str().unwrap();
        let err = run(&args(&["check", "--dir", dir])).unwrap_err();
        assert!(err.contains("limit"), "{err}");
        let err = run(&args(&["index", "--dir", dir, "--commit", &"a".repeat(40)])).unwrap_err();
        assert!(err.contains("limit"), "{err}");
        assert!(
            !tmp.path().join("index.json").exists(),
            "nothing is written"
        );
    }

    #[test]
    fn index_twice_gives_identical_bytes_and_check_mode_sees_stale() {
        let tmp = tree(&[("gateron/magnetic-jade.json", JADE)]);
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
