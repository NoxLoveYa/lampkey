//! `cargo xtask presets check|index`: the CI side of the preset system (`docs/PRESETS.md` §3).
//!
//! ```text
//! cargo xtask presets check [--dir presets] [--base REF]
//! cargo xtask presets index [--dir presets] [--check] [--commit SHA] [--generated TIMESTAMP]
//! ```
//!
//! `check` prints one `presets/<path>: <reason>` line per problem and exits 1 on any. With `--base` it also checks the
//! flashing of every preset that is not Lampkey's own and is new or changed since the commit where this branch left
//! `REF`, as the bot does for the form: a flash that refuses is a problem, one of typing is printed as a warning. CI
//! gives it for a pull request. `index` checks first, then rewrites `index.json` only when its presets changed;
//! `--check` writes nothing and exits 1 when the file is out of date.

pub(crate) mod check;
pub(crate) mod frame;
mod index;

use std::{collections::BTreeSet, io::ErrorKind, path::Path, process::Command};

use led_core::preset_index::Index;

use crate::{
    folder,
    index_bot::{Options, PLACEHOLDER_COMMIT, PLACEHOLDER_TIME},
    share_task,
};
use check::Checked;

const USAGE: &str = "usage: cargo xtask presets check [--dir DIR] [--base REF]\n       cargo xtask presets index [--dir DIR] [--check] [--commit SHA] [--generated TIMESTAMP]";

pub fn run(args: &[String]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    let mut rest = rest.to_vec();
    // `check` alone reads `--base`.
    let mut base = None;
    if command == "check"
        && let Some(at) = rest.iter().position(|a| a == "--base")
    {
        base = Some(rest.get(at + 1).ok_or(USAGE)?.clone());
        rest.drain(at..at + 2);
    }
    let options = Options::parse(&rest, USAGE)?;
    let dir = options.dir_or("presets");
    match command.as_str() {
        "check" => {
            let files = checked_files(&dir)?;
            check_index_file(&dir)?;
            fits_index(&files)?;
            if let Some(base) = base {
                check_flashing(&dir, &base, &files)?;
            }
            println!("presets: {} files ok", files.len());
            Ok(())
        }
        "index" => write_index(&dir, &options, &checked_files(&dir)?),
        _ => Err(USAGE.into()),
    }
}

/// The index CI would write for these files must be one the app reads.
pub(crate) fn fits_index(files: &[Checked]) -> Result<(), String> {
    let stamp = || Ok((PLACEHOLDER_TIME.into(), PLACEHOLDER_COMMIT.into()));
    // With no old index there is always one to write, dates and all.
    let new = index::merge(index::build(files)?, None, stamp)?.ok_or("no index")?;
    checked_json(&new).map(|_| ())
}

/// Loads and checks the folder; every problem is printed, and any is an error.
pub(crate) fn checked_files(dir: &Path) -> Result<Vec<Checked>, String> {
    let files = folder::load(dir, "presets")?;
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

/// The paths below `dir` of the files that are new or changed since the commit where this branch left `base`, also
/// those that are not committed yet.
fn changed_since(dir: &Path, base: &str) -> Result<BTreeSet<String>, String> {
    if base.starts_with('-') {
        return Err(format!("{base} is not a commit"));
    }
    let git = |args: &[&str]| -> Result<Vec<String>, String> {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .map_err(|e| format!("git: {e}"))?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            return Err(format!("git {}: {}", args[0], said.trim()));
        }
        let paths = String::from_utf8_lossy(&out.stdout);
        Ok(paths.split_terminator('\0').map(str::to_owned).collect())
    };
    let mut changed: BTreeSet<String> = git(&[
        "diff",
        "--merge-base",
        "--name-only",
        "--no-renames",
        "--relative",
        "-z",
        base,
        "--",
        ".",
    ])?
    .into_iter()
    .collect();
    changed.extend(git(&[
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
        ".",
    ])?);
    Ok(changed)
}

/// The flashing of the shared files that are new or changed since `base`, as the bot checks it.
fn check_flashing(dir: &Path, base: &str, files: &[Checked]) -> Result<(), String> {
    let changed = changed_since(dir, base)?;
    let own = led_core::preset::builtin();
    let (mut checked, mut refused) = (0, 0);
    for file in files {
        let path = format!("{}.json", file.id);
        if !changed.contains(&path) || own.iter().any(|(id, _)| *id == file.id) {
            continue;
        }
        checked += 1;
        match share_task::flashes(&file.preset) {
            Ok(None) => {}
            Ok(Some(warning)) => println!("presets/{path}: warning: {warning}"),
            Err(why) => {
                refused += 1;
                eprintln!("presets/{path}: {why}");
            }
        }
    }
    println!("presets: flashing checked for {checked} new or changed shared files");
    match refused {
        0 => Ok(()),
        n => Err(format!("presets: {n} problem(s)")),
    }
}

/// `index.json` is written by CI; a hand edit that breaks it breaks the app's list.
fn check_index_file(dir: &Path) -> Result<(), String> {
    match read_index(dir)? {
        IndexFile::Broken(why) => Err(format!("presets/index.json: {why}")),
        IndexFile::Read { skipped, .. } if skipped > 0 => Err(format!(
            "presets/index.json: {skipped} entries cannot be read"
        )),
        _ => Ok(()),
    }
}

/// What `presets/index.json` holds.
enum IndexFile {
    /// There is no file yet.
    Missing,
    /// The file is not text or not an index the app reads.
    Broken(String),
    Read {
        index: Index,
        skipped: usize,
    },
}

/// Reads the index. Only a missing file is `Missing`: any other read failure is an error, so a
/// permission problem is not mistaken for "write a fresh one".
fn read_index(dir: &Path) -> Result<IndexFile, String> {
    let bytes = match std::fs::read(dir.join("index.json")) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(IndexFile::Missing),
        Err(e) => return Err(format!("presets/index.json: {e}")),
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(IndexFile::Broken("the file is not UTF-8 text".into()));
    };
    Ok(match Index::parse_counting(&text) {
        Ok((index, skipped)) => IndexFile::Read { index, skipped },
        Err(e) => IndexFile::Broken(e.to_string()),
    })
}

/// The index as the file text (one line and a newline), after checking that the app reads the text
/// back as the same index: under [`led_core::preset_index::INDEX_LIMIT`], no entry left out.
fn checked_json(index: &Index) -> Result<String, String> {
    index
        .validate()
        .map_err(|e| format!("the new index is invalid: {e}"))?;
    let mut json = index.to_json().map_err(|e| e.to_string())?;
    json.push('\n');
    let (back, skipped) = Index::parse_counting(&json)
        .map_err(|e| format!("the new index would be refused by the app: {e}"))?;
    if back != *index {
        return Err(format!(
            "the new index does not read back as written ({skipped} entries unreadable)"
        ));
    }
    Ok(json)
}

fn write_index(dir: &Path, options: &Options, files: &[Checked]) -> Result<(), String> {
    // A broken old index is replaced; one that cannot be read at all is an error.
    let old = match read_index(dir)? {
        IndexFile::Read { index, .. } => Some(index),
        IndexFile::Missing | IndexFile::Broken(_) => None,
    };
    let entries = index::build(files)?;
    let count = entries.len();
    let Some(new) = index::merge(entries, old.as_ref(), || options.stamp(dir))? else {
        println!("presets/index.json is up to date ({count} presets)");
        return Ok(());
    };
    // Before anything is written (and in `--check`): a text the app would refuse is an error.
    let json = checked_json(&new)?;
    if options.check_only {
        return Err("presets/index.json is out of date: run `cargo xtask presets index`".into());
    }
    std::fs::write(dir.join("index.json"), json).map_err(|e| format!("presets/index.json: {e}"))?;
    println!("presets/index.json written ({count} presets)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use led_core::preset::{Kind, builtin};

    use super::*;

    /// The real `presets/` folder.
    fn repo_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../presets")
    }

    /// A copy of the real folder to write into.
    fn copy_of_repo_dir() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        for file in folder::load(&repo_dir(), "presets").unwrap() {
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
                .any(|c| c.preset.kind == Kind::Profile && c.preset.layout.is_some()),
            "a built-in preset with painted keys and a layout"
        );
    }

    #[test]
    fn a_bad_file_fails_the_check() {
        let tmp = copy_of_repo_dir();
        fs::write(tmp.path().join("effect/broken.json"), "{ not json").unwrap();
        fs::write(tmp.path().join("notes.json"), "{}").unwrap();
        // A file that is not built in and passes for one that is.
        let comet = r##"{ "schema": 4, "kind": "effect", "name": "Bare", "brightness": 1.0,
            "meta": { "author": "Lampkey" },
            "layers": [ { "effect": { "type": "scene", "scene": "comet", "colors": ["#ffffff"] } } ] }"##;
        fs::write(tmp.path().join("effect/bare.json"), comet).unwrap();
        let err = checked_files(tmp.path()).unwrap_err();
        assert_eq!(err, "presets: 3 problem(s)");
        let dir = tmp.path().to_str().unwrap();
        assert!(run(&args(&["check", "--dir", dir])).is_err());
    }

    #[test]
    fn a_broken_index_fails_the_check() {
        let tmp = copy_of_repo_dir();
        fs::write(tmp.path().join("index.json"), "{}").unwrap();
        let dir = tmp.path().to_str().unwrap();
        assert!(
            run(&args(&["check", "--dir", dir]))
                .unwrap_err()
                .starts_with("presets/index.json:")
        );
    }

    /// A pull request brings a preset that strobes: refused once the check is told what the branch left.
    #[test]
    fn a_new_or_changed_shared_file_is_played_for_flashing() {
        let tmp = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(args)
                .current_dir(tmp.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
        };
        let dir = tmp.path().join("presets");
        fs::create_dir_all(dir.join("effect")).unwrap();
        let strobe = r##"{"schema":2,"kind":"effect","name":"Old strobe","brightness":1,"layers":[{"effect":
            {"type":"spectrum","speed":4,"colors":["#000000","#ffffff","#000000","#ffffff","#000000","#ffffff",
            "#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff"]}}]}"##;
        fs::write(dir.join("effect/old.json"), strobe).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "first"]);
        // No built-ins: this folder has none of them.
        let files = |dir: &Path| check::check(&folder::load(dir, "presets").unwrap(), &[]).0;
        // What was there is not played again.
        check_flashing(&dir, "HEAD", &files(&dir)).unwrap();
        let new = strobe
            .replace("Old strobe", "New strobe")
            .replace("#ffffff", "#fefefe");
        fs::write(dir.join("effect/new.json"), new).unwrap();
        // Not added to git yet, then committed on a branch.
        for _ in 0..2 {
            assert_eq!(
                check_flashing(&dir, "main", &files(&dir)),
                Err("presets: 1 problem(s)".into())
            );
            git(&["checkout", "-q", "-B", "pr"]);
            git(&["add", "-A"]);
            git(&["commit", "-q", "--allow-empty", "-m", "a preset"]);
        }
        assert!(check_flashing(&dir, "nowhere", &files(&dir)).is_err());
    }

    /// Without `--base` in CI the flashing of a pull request is checked by nothing.
    #[test]
    fn ci_checks_the_flashing_of_a_pull_request() {
        let ci = include_str!("../../../.github/workflows/ci.yml");
        assert!(
            ci.contains(r#"presets check ${BASE:+--base "origin/$BASE"}"#),
            "{ci}"
        );
    }

    /// `count` profile presets on a 32 x 32 grid, each masking its first `keys` keys (a mask holds 256,
    /// so one layer per 256 keys).
    fn write_mask_presets(dir: &Path, count: usize, keys: usize) {
        let layers = (0..keys.div_ceil(256))
            .map(|l| {
                let mask = (l * 256..keys.min(l * 256 + 256))
                    .map(|i| format!("\"Grid{i}\""))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    r##"{{"effect":{{"type":"static","colors":["#102030"]}},"mask":[{mask}]}}"##
                )
            })
            // The base layer, without a mask.
            .chain([r##"{"effect":{"type":"static","colors":["#102030"]}}"##.to_owned()])
            .collect::<Vec<_>>()
            .join(",");
        for i in 0..count {
            let json = format!(
                r##"{{"schema":2,"kind":"profile","name":"Big {i}","layout":{{"id":"generic-32x32"}},
                "brightness":1.0,"layers":[{layers}]}}"##
            )
            // Each its own light: a shared preset is no copy of another.
            .replace("#102030", &format!("#1020{i:02x}"));
            fs::write(dir.join(format!("profile/big-{i}.json")), json).unwrap();
        }
    }

    #[test]
    fn an_index_the_app_would_refuse_fails_check_and_index() {
        let dir_arg = |tmp: &tempfile::TempDir| tmp.path().to_str().unwrap().to_owned();
        // Every file is a valid preset; one entry (1024 keys and their frame) is over its cap.
        let tmp = copy_of_repo_dir();
        write_mask_presets(tmp.path(), 1, 1024);
        let err = run(&args(&["check", "--dir", &dir_arg(&tmp)])).unwrap_err();
        assert!(
            err.contains("profile/big-0") && err.contains("16384"),
            "{err}"
        );

        // Each entry is within its cap, together they are over the 1 MiB the app reads.
        let tmp = copy_of_repo_dir();
        write_mask_presets(tmp.path(), 80, 800);
        let dir = dir_arg(&tmp);
        let err = run(&args(&["check", "--dir", &dir])).unwrap_err();
        assert!(
            err.contains("refused by the app") && err.contains("limit"),
            "{err}"
        );
        let err = run(&args(&[
            "index",
            "--dir",
            &dir,
            "--commit",
            &"a".repeat(40),
        ]))
        .unwrap_err();
        assert!(err.contains("refused by the app"), "{err}");
        assert!(
            !tmp.path().join("index.json").exists(),
            "nothing is written"
        );
    }

    #[test]
    fn an_index_file_that_cannot_be_read_is_not_a_missing_one() {
        let tmp = copy_of_repo_dir();
        let dir = tmp.path().to_str().unwrap();
        let path = tmp.path().join("index.json");
        // Not UTF-8 text: broken, so `check` fails and `index` replaces it.
        fs::write(&path, [0xff, 0xfe, 0xfd]).unwrap();
        assert!(
            run(&args(&["check", "--dir", dir]))
                .unwrap_err()
                .contains("not UTF-8")
        );
        run(&args(&["index", "--dir", dir, "--commit", &"a".repeat(40)])).unwrap();
        run(&args(&["check", "--dir", dir])).unwrap();
        // Unreadable (a folder where the file should be): an error, never "no index yet".
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(run(&args(&["check", "--dir", dir])).is_err());
        assert!(run(&args(&["index", "--dir", dir, "--commit", &"a".repeat(40)])).is_err());
        fs::remove_dir(&path).unwrap();
        assert!(matches!(read_index(tmp.path()), Ok(IndexFile::Missing)));
    }

    #[test]
    fn an_entry_the_app_would_skip_fails_the_check() {
        let tmp = copy_of_repo_dir();
        let dir = tmp.path().to_str().unwrap();
        run(&args(&["index", "--dir", dir, "--commit", &"a".repeat(40)])).unwrap();
        let path = tmp.path().join("index.json");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.replacen("\"frame\":\"", "\"frame\":\"zz", 1)).unwrap();
        assert!(
            run(&args(&["check", "--dir", dir]))
                .unwrap_err()
                .contains("1 entries cannot be read")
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
        assert_eq!(
            first.iter().filter(|&&b| b == b'\n').count(),
            1,
            "compact JSON: one line"
        );
        write_index(dir, &stale, &files).unwrap();

        let sunset = fs::read_to_string(dir.join("effect/sunset.json")).unwrap();
        fs::write(
            dir.join("effect/test-dawn.json"),
            sunset
                .replace("Sunset gradient", "Test dawn")
                .replace("Lampkey", "me")
                // Its own light: a shared preset is no copy of another.
                .replace("\"brightness\": 1.0", "\"brightness\": 0.9"),
        )
        .unwrap();
        write_index(dir, &fixed(&"c".repeat(40)), &checked_files(dir).unwrap()).unwrap();
        assert_ne!(fs::read(&index_path).unwrap(), first);
        let index = Index::parse(&fs::read_to_string(&index_path).unwrap()).unwrap();
        assert_eq!(index.commit, "c".repeat(40));
        assert_eq!(index.presets.len(), files.len() + 1);
    }
}
