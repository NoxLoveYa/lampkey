//! `cargo xtask share check|approve`: the bot behind the form `share-preset.yml` (`docs/PRESETS.md` §9).
//!
//! ```text
//! cargo xtask share check --event FILE --out DIR [--dir presets]
//! cargo xtask share approve --event FILE --comments FILE --out DIR [--dir presets]
//! ```
//!
//! It reads the event of an issue and, to approve, the issue's comments, and writes what the workflow's next job
//! posts and commits into `DIR`: `report.json` ([`Report`]), `comment.md` and, for a preset that passed,
//! `preset.json` and `preview.svg`. A refusal is a result, not a failure of the command.

mod approval;
mod comment;
mod flashes;
mod form;
mod preview;
mod review;

use std::{fs, path::Path, path::PathBuf};

use led_core::preset_index::sha256_hex;
use serde_json::{Value, json};

use crate::presets_task::checked_files;

const USAGE: &str = "usage: cargo xtask share check --event FILE --out DIR [--dir DIR]\n       cargo xtask share approve --event FILE --comments FILE --out DIR [--dir DIR]";

/// The comments of one issue, at most this long.
const COMMENTS_LIMIT: u64 = 16 * 1024 * 1024;

struct Options {
    event: PathBuf,
    /// `Some` to approve.
    comments: Option<PathBuf>,
    out: PathBuf,
    dir: PathBuf,
}

fn options(args: &[String]) -> Result<Options, String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    let (mut event, mut comments, mut out, mut dir) = (None, None, None, None);
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        let value = PathBuf::from(rest.next().ok_or(USAGE)?);
        *match arg.as_str() {
            "--event" => &mut event,
            "--comments" => &mut comments,
            "--out" => &mut out,
            "--dir" => &mut dir,
            _ => return Err(USAGE.into()),
        } = Some(value);
    }
    if !matches!(
        (command.as_str(), comments.is_some()),
        ("check", false) | ("approve", true)
    ) {
        return Err(USAGE.into());
    }
    Ok(Options {
        event: event.ok_or(USAGE)?,
        comments,
        out: out.ok_or(USAGE)?,
        dir: dir.unwrap_or_else(|| crate::site_task::root().join("presets")),
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    answer(&options(args)?, flashes::flashes)
}

/// What the workflow reads: `status` is `passed`, `refused`, or `recheck` (an approval of another text).
fn report(status: &str, accepted: Option<&review::Accepted>) -> Value {
    match accepted {
        Some(a) => json!({
            "status": status,
            "kind": a.id.kind(),
            "slug": a.id.slug(),
            "sha256": sha256_hex(&a.file),
        }),
        None => json!({ "status": status }),
    }
}

fn answer(
    options: &Options,
    flashes: impl FnOnce(&Path) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let issue = form::read_event(&options.event)?;
    let existing = checked_files(&options.dir)?;
    let write = |name: &str, bytes: &[u8]| {
        fs::write(options.out.join(name), bytes).map_err(|e| format!("{name}: {e}"))
    };
    fs::create_dir_all(&options.out).map_err(|e| e.to_string())?;

    let mut outcome = review::review(issue.body.as_deref().unwrap_or_default(), existing);
    if let Ok(accepted) = &outcome {
        write("preset.json", &accepted.file)?;
        if let Some(why) = flashes(&options.out.join("preset.json"))? {
            outcome = Err(format!(
                "It flashes a key more than 3 times a second, which can trigger seizures. Slow it down or calm its \
                 colours.\n{why}"
            ));
        }
    }
    let (status, text, accepted) = match outcome {
        Err(reason) => ("refused", comment::refused(&reason), None),
        Ok(accepted) => {
            write("preview.svg", preview::svg(&accepted.preset)?.as_bytes())?;
            let stale = match &options.comments {
                None => None,
                Some(path) => {
                    let comments =
                        approval::parse_comments(&form::read_capped(path, COMMENTS_LIMIT)?)?;
                    let sha256 = sha256_hex(&accepted.file);
                    approval::approval(&comments, &sha256, &issue.updated_at).err()
                }
            };
            let status = if stale.is_some() { "recheck" } else { "passed" };
            let text = comment::passed(&accepted, stale.as_deref());
            (status, text, Some(accepted))
        }
    };
    write("comment.md", text.as_bytes())?;
    write(
        "report.json",
        report(status, accepted.as_ref()).to_string().as_bytes(),
    )?;
    println!("{status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share_task::review::tests::{WAVE, body};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    /// One run on an issue with `preset`, against the repository's presets: the status and the files.
    fn run_on(
        preset: &str,
        comments: Option<&str>,
        flash: Option<&str>,
    ) -> (Value, PathBuf, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let (event, out) = (tmp.path().join("event.json"), tmp.path().join("out"));
        let issue =
            json!({ "issue": { "body": body(preset), "updated_at": "2026-12-30T10:00:00Z" } });
        fs::write(&event, issue.to_string()).unwrap();
        let comments = comments.map(|text| {
            let path = tmp.path().join("comments.ndjson");
            fs::write(&path, text).unwrap();
            path
        });
        let options = Options {
            event,
            comments,
            out: out.clone(),
            dir: crate::site_task::root().join("presets"),
        };
        answer(&options, |_| Ok(flash.map(str::to_owned))).unwrap();
        let report = fs::read_to_string(out.join("report.json")).unwrap();
        (serde_json::from_str(&report).unwrap(), out, tmp)
    }

    #[test]
    fn a_check_writes_the_file_it_would_publish_and_an_approval_needs_its_hash() {
        let (report, out, _tmp) = run_on(WAVE, None, None);
        assert_eq!(
            (&report["status"], &report["kind"], &report["slug"]),
            (&json!("passed"), &json!("effect"), &json!("harbour-road"))
        );
        let file = fs::read(out.join("preset.json")).unwrap();
        assert_eq!(report["sha256"], sha256_hex(&file).as_str());
        let answer = fs::read_to_string(out.join("comment.md")).unwrap();
        assert!(answer.starts_with(&approval::marker(Some(&sha256_hex(&file)))));
        assert!(
            fs::read_to_string(out.join("preview.svg"))
                .unwrap()
                .starts_with("<svg")
        );

        let checked = json!({ "user": "github-actions[bot]", "body": answer, "created_at": "2026-12-30T09:00:00Z" });
        let (report, ..) = run_on(WAVE, Some(&checked.to_string()), None);
        assert_eq!(report["status"], "passed");
        let edited = WAVE.replace("#0000ff", "#00ff00");
        let (report, ..) = run_on(&edited, Some(&checked.to_string()), None);
        assert_eq!(report["status"], "recheck");
    }

    #[test]
    fn a_preset_that_flashes_or_fails_is_refused_and_leaves_no_hash() {
        for (preset, flash) in [(WAVE, Some("9 a second")), ("{", None)] {
            let (report, out, _tmp) = run_on(preset, None, flash);
            assert_eq!(report, json!({ "status": "refused" }));
            assert!(
                fs::read_to_string(out.join("comment.md"))
                    .unwrap()
                    .contains("did not pass")
            );
        }
    }

    #[test]
    fn the_options_of_each_command() {
        assert!(options(&args(&["check", "--event", "e", "--out", "o"])).is_ok());
        let approve = args(&["approve", "--event", "e", "--comments", "c", "--out", "o"]);
        assert!(options(&approve).is_ok());
        for bad in [
            &["check", "--event", "e"][..],
            &["approve", "--event", "e", "--out", "o"],
            &["check", "--event", "e", "--comments", "c", "--out", "o"],
            &["publish", "--event", "e", "--out", "o"],
            &["check", "--event"],
        ] {
            assert!(options(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
