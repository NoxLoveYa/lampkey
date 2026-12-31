//! `cargo xtask share check|approve`: the bot behind the form `share-preset.yml` (`docs/PRESETS.md` 9).
//!
//! ```text
//! cargo xtask share check --event FILE --out DIR [--dir presets]
//! cargo xtask share approve --issue FILE --comment FILE --repo OWNER/NAME --issue-id ID --out DIR [--dir presets]
//! ```
//!
//! `check` reads the event of an issue; `approve` the issue as it is now and the comment that approves it. Both write
//! what the workflow's next job posts and commits into `DIR`: `report.json`, `comment.md` and, for a preset that
//! passed, `preset.json` and `preview.svg`. A refusal is a result, not a failure of the command.

mod approval;
mod comment;
mod flashes;
mod form;
mod lookalike;
mod preview;
mod review;
pub(crate) mod rules;
#[cfg(test)]
mod steps_tests;

use std::{fs, path::PathBuf};

use led_core::{preset::Preset, preset_index::sha256_hex};
use serde_json::{Value, json};

use crate::presets_task::checked_files;
pub(crate) use flashes::flashes;

const USAGE: &str = "usage: cargo xtask share check --event FILE --out DIR [--dir DIR]\n       cargo xtask share approve --issue FILE --comment FILE --repo OWNER/NAME --issue-id ID --out DIR [--dir DIR]";

#[derive(Debug)]
enum Command {
    Check {
        event: PathBuf,
    },
    Approve {
        issue: PathBuf,
        comment: PathBuf,
        repo: String,
        issue_id: u64,
    },
}

#[derive(Debug)]
struct Options {
    command: Command,
    out: PathBuf,
    dir: PathBuf,
}

fn options(args: &[String]) -> Result<Options, String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    let mut values = std::collections::BTreeMap::new();
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        let value = rest.next().ok_or(USAGE)?;
        if values.insert(arg.as_str(), value.as_str()).is_some() {
            return Err(USAGE.into());
        }
    }
    let mut take = |name: &str| values.remove(name).map(str::to_owned).ok_or(USAGE);
    let command = match command.as_str() {
        "check" => Command::Check {
            event: take("--event")?.into(),
        },
        "approve" => Command::Approve {
            issue: take("--issue")?.into(),
            comment: take("--comment")?.into(),
            repo: take("--repo")?,
            issue_id: take("--issue-id")?.parse().map_err(|_| USAGE)?,
        },
        _ => return Err(USAGE.into()),
    };
    let out = take("--out")?.into();
    let dir = take("--dir")
        .map(PathBuf::from)
        .unwrap_or_else(|_| crate::site_task::root().join("presets"));
    if !values.is_empty() {
        return Err(USAGE.into());
    }
    Ok(Options { command, out, dir })
}

pub fn run(args: &[String]) -> Result<(), String> {
    answer(&options(args)?, flashes)
}

/// What the workflow reads. `status` is `passed`, `refused`, `recheck` (the approval names another version) or
/// `withdrawn` (nothing may be published or said).
fn report(status: &str, body: &str, accepted: Option<&review::Accepted>) -> Value {
    let mut report = json!({ "status": status, "body_sha256": sha256_hex(body.as_bytes()) });
    if let Some(a) = accepted {
        report["kind"] = a.id.kind().as_str().into();
        report["slug"] = a.id.slug().into();
        report["sha256"] = sha256_hex(&a.file).into();
    }
    report
}

fn answer(
    options: &Options,
    flashes: impl FnOnce(&Preset) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let write = |name: &str, bytes: &[u8]| {
        fs::write(options.out.join(name), bytes).map_err(|e| format!("{name}: {e}"))
    };
    fs::create_dir_all(&options.out).map_err(|e| e.to_string())?;

    let (issue, code) = match &options.command {
        Command::Check { event } => (form::read_issue(event)?, None),
        Command::Approve {
            issue,
            comment,
            repo,
            issue_id,
        } => {
            let issue = form::read_issue(issue)?;
            let comment = approval::read_comment(comment)?;
            match approval::standing(&issue, &comment, repo, *issue_id) {
                Ok(code) => (issue, Some(code.to_owned())),
                Err(why) => {
                    write("comment.md", format!("Not published: {why}.\n").as_bytes())?;
                    let report = report("withdrawn", issue.text(), None);
                    write("report.json", report.to_string().as_bytes())?;
                    println!("withdrawn: {why}");
                    return Ok(());
                }
            }
        }
    };

    let mut outcome = review::review(issue.text(), checked_files(&options.dir)?);
    let mut warning = None;
    if let Ok(accepted) = &outcome {
        match flashes(&accepted.preset) {
            Ok(of_flashing) => warning = of_flashing,
            Err(why) => outcome = Err(why),
        }
    }
    let (status, text, accepted) = match outcome {
        Err(reason) => ("refused", comment::refused(&reason), None),
        Ok(accepted) => {
            write("preset.json", &accepted.file)?;
            write("preview.svg", preview::svg(&accepted.preset)?.as_bytes())?;
            let (status, lead) = match &code {
                Some(code) if *code != sha256_hex(&accepted.file) => {
                    ("recheck", comment::Lead::OtherCode(code))
                }
                _ => ("passed", comment::Lead::Review),
            };
            let text = comment::passed(&accepted, &issue.login, lead, warning.as_deref());
            (status, text, Some(accepted))
        }
    };
    write("comment.md", text.as_bytes())?;
    write(
        "report.json",
        report(status, issue.text(), accepted.as_ref())
            .to_string()
            .as_bytes(),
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

    fn issue(preset: &str, state: &str) -> Value {
        json!({
            "id": 7, "body": body(preset), "state": state, "locked": false,
            "user": { "login": "mika" }, "labels": [{ "name": "preset" }],
            "repository_url": "https://api.github.com/repos/o/r",
        })
    }

    /// One run on an issue with `preset`, against the repository's presets: the report and the folder of the run.
    /// `approval` is the body of the approving comment, `flash` what the flash check says.
    fn run_on(
        preset: &str,
        state: &str,
        approval: Option<&str>,
        flash: Result<Option<&str>, &str>,
    ) -> (Value, PathBuf, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let (issue_file, out) = (tmp.path().join("issue.json"), tmp.path().join("out"));
        fs::write(&issue_file, issue(preset, state).to_string()).unwrap();
        let command = match approval {
            None => Command::Check { event: issue_file },
            Some(text) => {
                let path = tmp.path().join("comment.json");
                let comment = json!({
                    "body": text, "created_at": "2026-12-30T10:00:00Z", "updated_at": "2026-12-30T10:00:00Z",
                    "issue_url": "https://api.github.com/repos/o/r/issues/3", "user": { "type": "User" },
                });
                fs::write(&path, comment.to_string()).unwrap();
                Command::Approve {
                    issue: issue_file,
                    comment: path,
                    repo: "o/r".into(),
                    issue_id: 7,
                }
            }
        };
        let options = Options {
            command,
            out: out.clone(),
            dir: crate::site_task::root().join("presets"),
        };
        answer(&options, |_| {
            flash.map(|w| w.map(str::to_owned)).map_err(str::to_owned)
        })
        .unwrap();
        let report = fs::read_to_string(out.join("report.json")).unwrap();
        (serde_json::from_str(&report).unwrap(), out, tmp)
    }

    /// The line the review comment gives to copy.
    fn approval_line(out: &std::path::Path) -> String {
        let comment = fs::read_to_string(out.join("comment.md")).unwrap();
        comment
            .lines()
            .find(|l| l.starts_with("/approve "))
            .unwrap()
            .to_owned()
    }

    #[test]
    fn the_line_of_the_review_approves_that_version_and_no_other() {
        let (report, out, _tmp) = run_on(WAVE, "open", None, Ok(None));
        assert_eq!(
            (&report["status"], &report["kind"], &report["slug"]),
            (&json!("passed"), &json!("effect"), &json!("harbour-road"))
        );
        let file = fs::read(out.join("preset.json")).unwrap();
        assert_eq!(report["sha256"], sha256_hex(&file).as_str());
        assert_eq!(
            report["body_sha256"],
            sha256_hex(body(WAVE).as_bytes()).as_str()
        );
        assert!(
            fs::read_to_string(out.join("preview.svg"))
                .unwrap()
                .starts_with("<svg")
        );
        let line = approval_line(&out);

        let (report, ..) = run_on(WAVE, "open", Some(&line), Ok(None));
        assert_eq!(report["status"], "passed");
        // Edited after the review: the old line names nothing, and the answer holds the new one.
        let edited = WAVE.replace("#0000ff", "#00ff00");
        let (report, out, _tmp) = run_on(&edited, "open", Some(&line), Ok(None));
        assert_eq!(report["status"], "recheck");
        assert_ne!(approval_line(&out), line);
        // Words count too.
        let renamed = WAVE.replace("mika", "rr");
        assert_eq!(
            run_on(&renamed, "open", Some(&line), Ok(None)).0["status"],
            "recheck"
        );
    }

    #[test]
    fn an_issue_that_is_closed_publishes_nothing() {
        let line = approval::line(&"a".repeat(64));
        let (report, out, _tmp) = run_on(WAVE, "closed", Some(&line), Ok(None));
        assert_eq!(report["status"], "withdrawn");
        assert!(!out.join("preset.json").exists());
    }

    #[test]
    fn a_warning_stands_before_the_approval_line_and_stops_neither_run() {
        let warned = Ok(Some("**Flashes while typing.** 6 a second."));
        let (report, out, _tmp) = run_on(WAVE, "open", None, warned);
        assert_eq!(report["status"], "passed");
        let comment = fs::read_to_string(out.join("comment.md")).unwrap();
        let (before, after) = comment.split_once("Submitted by").unwrap();
        assert!(before.contains("**Flashes while typing.**"), "{comment}");
        assert!(after.contains("/approve "), "{comment}");
        let line = approval_line(&out);
        let (report, out, _tmp) = run_on(WAVE, "open", Some(&line), warned);
        assert_eq!(report["status"], "passed");
        assert!(out.join("preset.json").exists());
        let (_, out, _tmp) = run_on(WAVE, "open", None, Ok(None));
        let comment = fs::read_to_string(out.join("comment.md")).unwrap();
        assert!(!comment.contains("Flashes"), "{comment}");
    }

    #[test]
    fn a_preset_that_flashes_or_fails_is_refused_and_leaves_no_file() {
        for (preset, flash) in [(WAVE, Err("9 a second")), ("{", Ok(None))] {
            let (report, out, _tmp) = run_on(preset, "open", None, flash);
            assert_eq!(report["status"], "refused");
            assert!(report["sha256"].is_null() && !out.join("preset.json").exists());
            let comment = fs::read_to_string(out.join("comment.md")).unwrap();
            assert!(comment.contains("did not pass") && !comment.contains("/approve"));
        }
    }

    #[test]
    fn the_options_of_each_command() {
        assert!(options(&args(&["check", "--event", "e", "--out", "o"])).is_ok());
        let approve = [
            "approve",
            "--issue",
            "i",
            "--comment",
            "c",
            "--repo",
            "o/r",
            "--issue-id",
            "7",
            "--out",
            "o",
        ];
        assert!(options(&args(&approve)).is_ok());
        for bad in [
            &["check", "--event", "e"][..],
            &approve[..9],
            &["check", "--event", "e", "--comment", "c", "--out", "o"],
            &["publish", "--event", "e", "--out", "o"],
            &["check", "--event"],
        ] {
            assert!(options(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
