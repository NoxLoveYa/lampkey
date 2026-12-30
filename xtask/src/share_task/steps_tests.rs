//! The shell steps of the preset bot's workflows (`.github/scripts/preset`, and the gate inside `preset-check.yml`),
//! run with bash against a fake `gh` and a git repository of their own. They run on Ubuntu; here they need Git's bash
//! and `jq`, and macOS has neither the `stat` nor the `date` they use.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use led_core::preset_index::sha256_hex;
use serde_json::{Value, json};

/// Answers `gh api` from the files of `$GH_FIXTURES` (`<path without repos/o/r/, / as _>`, `….error` for a failure)
/// and writes down in `log` what would be changed.
const FAKE_GH: &str = r#"#!/usr/bin/env bash
set -euo pipefail
log() { printf '%s\n' "$*" >> "$GH_FIXTURES/log"; }
if [[ $1 == issue ]]; then
  verb=$2
  shift 3
  case $verb in
    comment) if [[ $1 == --body-file ]]; then log "comment: $(cat "$2")"; else log "comment: $2"; fi ;;
    edit) log "label +$2" ;;
    close) log close ;;
  esac
  exit 0
fi
shift
method=GET path= filter=
while (($#)); do
  case $1 in
    -X) method=$2; shift ;;
    --jq) filter=$2; shift ;;
    -f | -F | -H) shift ;;
    repos/*) path=${1#repos/o/r/} ;;
  esac
  shift
done
name=${path%%\?*}
name=${name//\//_}
if [[ -f $GH_FIXTURES/$name.error ]]; then
  echo "gh: no (HTTP $(cat "$GH_FIXTURES/$name.error"))" >&2
  exit 1
fi
if [[ $method == DELETE ]]; then log "label -${path##*/}"; exit 0; fi
test -f "$GH_FIXTURES/$name" || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
if [[ -n $filter ]]; then jq -r "$filter" "$GH_FIXTURES/$name"; else cat "$GH_FIXTURES/$name"; fi
"#;

/// Puts the fake `gh` before every other one, then runs the script `$0` as a workflow step does.
const WRAP: &str = r#"if command -v cygpath > /dev/null; then FAKE_BIN=$(cygpath -u "$FAKE_BIN"); fi
PATH="$FAKE_BIN:$PATH" exec bash -e "$0""#;

const BODY: &str = "### Preset\n\nthe text of the issue";
const PRESET: &str = "{\"schema\":2,\"kind\":\"effect\",\"name\":\"Harbour road\",\"layers\":[]}\n";
const AT: &str = "2026-12-30T10:00:00Z";

fn root() -> PathBuf {
    crate::site_task::root()
}

fn slashed(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

/// Git's bash and the `jq` it finds. `None` skips the test, never on a CI runner.
fn shell() -> Option<(PathBuf, String)> {
    let bash = if cfg!(windows) {
        let programs = std::env::var_os("ProgramFiles").map(PathBuf::from)?;
        programs.join("Git/bin/bash.exe")
    } else {
        PathBuf::from("bash")
    };
    let jq = (!cfg!(target_os = "macos"))
        .then(|| {
            Command::new(&bash)
                .args(["-c", "command -v jq"])
                .output()
                .ok()
        })
        .flatten()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    match jq {
        Some(jq) => Some((bash, jq)),
        None => {
            assert!(std::env::var_os("CI").is_none(), "bash and jq are needed");
            eprintln!("skipped: the workflow steps need bash, jq and GNU tools");
            None
        }
    }
}

struct Rig {
    tmp: tempfile::TempDir,
    bash: PathBuf,
}

/// What a step did: whether it ended well, its outputs, and what it changed on GitHub.
#[derive(Debug)]
#[expect(dead_code, reason = "`stderr` is shown when a test fails")]
struct Step {
    ok: bool,
    out: BTreeMap<String, String>,
    log: String,
    stderr: String,
}

impl Rig {
    /// A repository `work` with one commit on the main of `origin`, an open issue and the owner's approval of
    /// [`PRESET`] as a checked file in `in`.
    fn new() -> Option<Self> {
        let (bash, jq) = shell()?;
        let rig = Self {
            tmp: tempfile::tempdir().unwrap(),
            bash,
        };
        for dir in ["bin", "gh", "in", "temp", "work/presets/effect"] {
            fs::create_dir_all(rig.path(dir)).unwrap();
        }
        fs::write(rig.path("gitconfig"), "").unwrap();
        rig.tool("gh", FAKE_GH);
        if cfg!(windows) {
            // Windows' jq ends lines with CR LF unless told otherwise.
            rig.tool(
                "jq",
                &format!("#!/usr/bin/env bash\nexec '{jq}' -b \"$@\"\n"),
            );
        }
        rig.git("", &["init", "-q", "--bare", "-b", "main", "origin.git"]);
        rig.git("work", &["init", "-q", "-b", "main"]);
        rig.git("work", &["remote", "add", "origin", "../origin.git"]);
        rig.commit("work", "presets/effect/first.json", "{}", "first");

        rig.issue(|_| {});
        rig.comment(|_| {});
        rig.fixture(
            "collaborators_owner_permission",
            &json!({"permission": "admin"}),
        );
        rig.fixture(
            "issues_3_events",
            &json!([{"event": "closed", "created_at": "2026-12-29T00:00:00Z"}]),
        );
        rig.fixture("issues_3_comments", &json!([]));
        rig.checked("passed", PRESET, "harbour-road");
        Some(rig)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    fn tool(&self, name: &str, script: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn fixture(&self, name: &str, value: &Value) {
        fs::write(self.path("gh").join(name), value.to_string()).unwrap();
    }

    /// `gh api` on `name` answers with the HTTP `status`.
    fn fails(&self, name: &str, status: u16) {
        fs::write(
            self.path("gh").join(format!("{name}.error")),
            status.to_string(),
        )
        .unwrap();
    }

    fn issue(&self, edit: impl FnOnce(&mut Value)) {
        let mut issue = json!({
            "id": 7, "number": 3, "body": BODY, "state": "open", "locked": false, "labels": [{"name": "preset"}],
            "repository_url": "https://api.github.com/repos/o/r", "user": {"login": "mika"},
        });
        edit(&mut issue);
        self.fixture("issues_3", &issue);
    }

    fn comment(&self, edit: impl FnOnce(&mut Value)) {
        let mut comment = json!({
            "body": format!("/approve {}", sha256_hex(PRESET.as_bytes())), "created_at": AT, "updated_at": AT,
            "issue_url": "https://api.github.com/repos/o/r/issues/3", "user": {"login": "owner"},
        });
        edit(&mut comment);
        self.fixture("issues_comments_5", &comment);
    }

    /// What the checking job hands over.
    fn checked(&self, status: &str, preset: &str, slug: &str) {
        let report = json!({
            "status": status, "kind": "effect", "slug": slug, "sha256": sha256_hex(preset.as_bytes()),
            "body_sha256": sha256_hex(BODY.as_bytes()),
        });
        fs::write(self.path("in/report.json"), report.to_string()).unwrap();
        fs::write(self.path("in/comment.md"), "what the check says\n").unwrap();
        fs::write(self.path("in/preset.json"), preset).unwrap();
    }

    fn git(&self, dir: &str, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(self.path(dir))
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn commit(&self, dir: &str, file: &str, text: &str, subject: &str) {
        let path = self.path(dir).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self.git(dir, &["add", "--", file]);
        self.git(dir, &["commit", "-q", "-m", subject]);
        self.git(dir, &["push", "-q", "origin", "HEAD:main"]);
        self.git(dir, &["fetch", "-q", "origin"]);
    }

    /// The commits of main, newest first.
    fn main_log(&self) -> Vec<String> {
        self.git("origin.git", &["log", "--format=%s", "main"])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Runs a step in `work` with the fake `gh`; `more` adds to and replaces the variables every step gets.
    fn step(&self, script: &Path, more: &[(&str, &str)]) -> Step {
        let base = self.git("work", &["rev-parse", "HEAD"]);
        let (output, log) = (self.path("output"), self.path("gh/log"));
        fs::write(&output, "").unwrap();
        fs::write(&log, "").unwrap();
        let mut command = Command::new(&self.bash);
        command
            .args(["-c", WRAP, &slashed(script)])
            .current_dir(self.path("work"))
            .env("FAKE_BIN", self.path("bin"))
            .env("GIT_CONFIG_GLOBAL", self.path("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Git's bash would rewrite an argument like /repos/o/r into a Windows path.
            .env("MSYS_NO_PATHCONV", "1")
            .env("MSYS2_ARG_CONV_EXCL", "*")
            .env("GH_FIXTURES", slashed(&self.path("gh")))
            .env("GITHUB_OUTPUT", slashed(&output))
            .env("RUNNER_TEMP", slashed(&self.path("temp")))
            .env("IN", slashed(&self.path("in")))
            .envs([
                ("GH_TOKEN", "x"),
                ("GH_REPO", "o/r"),
                ("NUMBER", "3"),
                ("ISSUE_ID", "7"),
                ("COMMENT", "5"),
                ("BASE", base.as_str()),
                ("FILES", "https://github.com/o/r/actions/runs/1/artifacts/2"),
            ])
            .envs(more.iter().copied());
        let out = command.output().unwrap();
        Step {
            ok: out.status.success(),
            out: fs::read_to_string(output)
                .unwrap()
                .lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
            log: fs::read_to_string(log).unwrap(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn script(&self, name: &str, more: &[(&str, &str)]) -> Step {
        self.step(&root().join(".github/scripts/preset").join(name), more)
    }

    fn result(step: &Step) -> &str {
        step.out.get("result").map_or("", String::as_str)
    }
}

const SUBJECT: &str = "feat: the shared preset harbour-road (#3)";

#[test]
fn an_approval_commits_once_and_a_run_after_it_goes_on_from_the_commit() {
    let Some(rig) = Rig::new() else { return };
    let base = rig.git("work", &["rev-parse", "HEAD"]);
    let before = rig.script("published.sh", &[]);
    assert!(before.ok && before.out.is_empty(), "{before:?}");

    let first = rig.script("publish.sh", &[]);
    assert!(first.ok, "{first:?}");
    assert_eq!(Rig::result(&first), "published", "{first:?}");
    assert_eq!(first.out["id"], "effect/harbour-road");
    assert_eq!(rig.main_log(), [SUBJECT, "first"]);
    assert_eq!(
        rig.git(
            "origin.git",
            &["show", "main:presets/effect/harbour-road.json"]
        ),
        PRESET.trim()
    );

    // The job that pushed died before it said so: its rerun, and a rerun of everything.
    rig.git("work", &["checkout", "-q", &base]);
    rig.issue(|i| i["state"] = "closed".into());
    let again = rig.script("publish.sh", &[("BASE", &base)]);
    assert_eq!(
        (Rig::result(&again), again.out["id"].as_str()),
        ("published", "effect/harbour-road"),
        "{again:?}"
    );
    let found = rig.script("published.sh", &[]);
    assert_eq!(found.out["id"], "effect/harbour-road", "{found:?}");
    assert_eq!(rig.main_log().len(), 2);
}

#[test]
fn an_issue_publishes_one_preset() {
    let Some(rig) = Rig::new() else { return };
    assert_eq!(Rig::result(&rig.script("publish.sh", &[])), "published");
    let other = PRESET.replace("Harbour road", "Other road");
    rig.checked("passed", &other, "other-road");
    rig.comment(|c| c["body"] = format!("/approve {}", sha256_hex(other.as_bytes())).into());
    let step = rig.script("publish.sh", &[]);
    assert_eq!(Rig::result(&step), "none", "{step:?}");
    assert!(step.log.contains("published a preset already"), "{step:?}");
    assert_eq!(rig.main_log().len(), 2);
}

#[test]
fn when_main_moved_nothing_is_pushed() {
    let Some(rig) = Rig::new() else { return };
    let base = rig.git("work", &["rev-parse", "HEAD"]);
    rig.commit("work", "presets/effect/meanwhile.json", "{}", "meanwhile");
    rig.git("work", &["checkout", "-q", &base]);
    let step = rig.script("publish.sh", &[]);
    assert!(step.ok, "{step:?}");
    assert_eq!(Rig::result(&step), "moved", "{step:?}");
    assert_eq!(rig.main_log(), ["meanwhile", "first"]);
}

#[test]
fn what_takes_an_approval_back() {
    type Change = fn(&Rig);
    let changes: [(&str, Change); 11] = [
        ("closed", |r| r.issue(|i| i["state"] = "closed".into())),
        ("locked", |r| r.issue(|i| i["locked"] = true.into())),
        ("transferred", |r| r.issue(|i| i["id"] = 8.into())),
        ("deleted", |r| r.fails("issues_3", 410)),
        ("edited issue", |r| {
            r.issue(|i| i["body"] = "another text".into())
        }),
        ("published label", |r| {
            r.issue(|i| i["labels"] = json!([{"name": "published"}]));
        }),
        ("comment deleted", |r| r.fails("issues_comments_5", 404)),
        ("comment edited", |r| {
            r.comment(|c| c["updated_at"] = "2026-12-30T11:00:00Z".into())
        }),
        ("another code", |r| {
            r.comment(|c| c["body"] = format!("/approve {}", "a".repeat(64)).into())
        }),
        ("approver may not write", |r| {
            r.fixture(
                "collaborators_owner_permission",
                &json!({"permission": "read"}),
            );
        }),
        ("closed and opened again since", |r| {
            r.fixture(
                "issues_3_events",
                &json!([{"event": "closed", "created_at": "2026-12-30T10:00:05Z"}]),
            );
        }),
    ];
    for (what, change) in changes {
        let Some(rig) = Rig::new() else { return };
        change(&rig);
        let step = rig.script("publish.sh", &[]);
        assert!(step.ok, "{what}: {step:?}");
        assert_eq!(Rig::result(&step), "none", "{what}: {step:?}");
        assert!(!step.log.contains("comment:"), "{what}: {step:?}");
        assert_eq!(rig.main_log(), ["first"], "{what}");
    }
}

#[test]
fn an_api_failure_fails_the_step_and_publishes_nothing() {
    for name in [
        "issues_3",
        "issues_comments_5",
        "collaborators_owner_permission",
        "issues_3_events",
    ] {
        let Some(rig) = Rig::new() else { return };
        rig.fails(name, 502);
        let step = rig.script("publish.sh", &[]);
        assert!(!step.ok, "{name}: {step:?}");
        assert_eq!(rig.main_log(), ["first"], "{name}");
    }
}

#[test]
fn only_the_expected_files_of_the_check_are_taken() {
    type Change = fn(&Rig);
    let changes: [(&str, Change); 4] = [
        ("another file", |r| {
            fs::write(r.path("in/run.sh"), "").unwrap()
        }),
        ("a preset that is not the one reported", |r| {
            fs::write(r.path("in/preset.json"), "{}").unwrap();
        }),
        ("a slug that is a path", |r| {
            r.checked("passed", PRESET, "../x")
        }),
        ("a status of its own", |r| {
            r.checked("sure", PRESET, "harbour-road")
        }),
    ];
    for (what, change) in changes {
        let Some(rig) = Rig::new() else { return };
        change(&rig);
        let step = rig.script("publish.sh", &[]);
        assert!(!step.ok, "{what}: {step:?}");
        assert_eq!(rig.main_log(), ["first"], "{what}");
    }
}

#[test]
fn a_check_that_did_not_pass_is_said_only_on_an_issue_that_takes_it() {
    let Some(rig) = Rig::new() else { return };
    rig.checked("refused", PRESET, "harbour-road");
    let step = rig.script("publish.sh", &[]);
    assert_eq!(Rig::result(&step), "none", "{step:?}");
    for line in [
        "label +needs-fix",
        "comment: what the check says",
        "actions/runs/1/artifacts/2",
        "label -approved",
    ] {
        assert!(step.log.contains(line), "{line}: {step:?}");
    }
    rig.issue(|i| i["locked"] = true.into());
    assert_eq!(rig.script("publish.sh", &[]).log, "");
    assert_eq!(rig.main_log(), ["first"]);
}

#[test]
fn only_a_line_of_someone_who_may_write_goes_on() {
    let Some(rig) = Rig::new() else { return };
    let ran = |sender: &str| rig.script("approver.sh", &[("SENDER", sender)]);
    let owner = ran("owner");
    assert_eq!(
        owner.out.get("ok").map(String::as_str),
        Some("true"),
        "{owner:?}"
    );
    rig.fixture(
        "collaborators_stranger_permission",
        &json!({"permission": "read"}),
    );
    let stranger = ran("stranger");
    assert!(
        stranger.ok && stranger.out.is_empty() && stranger.log.is_empty(),
        "{stranger:?}"
    );
    rig.comment(|c| c["body"] = "/approve please".into());
    let wrong = ran("owner");
    assert!(
        wrong.ok && wrong.out.is_empty() && wrong.log.contains("post the line"),
        "{wrong:?}"
    );
    rig.fails("collaborators_owner_permission", 500);
    assert!(!ran("owner").ok);
}

#[test]
fn a_reply_goes_only_to_the_text_it_is_about() {
    let Some(rig) = Rig::new() else { return };
    let files = "https://github.com/o/r/actions/runs/1/artifacts/2";
    let reply = || rig.script("reply.sh", &[]);
    let said = reply();
    assert!(said.ok, "{said:?}");
    for line in [
        "comment: what the check says",
        files,
        "label +checked",
        "label +preset",
    ] {
        assert!(said.log.contains(line), "{line}: {said:?}");
    }
    rig.issue(|i| i["body"] = "another text".into());
    assert_eq!(reply().log, "");
    rig.issue(|i| i["state"] = "closed".into());
    assert_eq!(reply().log, "");
}

#[test]
fn live_is_said_once_and_only_of_what_is_live() {
    let Some(rig) = Rig::new() else { return };
    let listed =
        |ids: Value| rig.fixture("contents_presets_index.json", &json!({ "presets": ids }));
    let live = |site: &str| rig.script("live.sh", &[("ID", "effect/harbour-road"), ("SITE", site)]);

    listed(json!([]));
    let not_yet = live("success");
    assert!(!not_yet.ok && not_yet.log.is_empty(), "{not_yet:?}");

    listed(json!([{"id": "effect/harbour-road"}]));
    let app = live("failure");
    assert!(
        app.ok && app.log.contains("does not show it yet"),
        "{app:?}"
    );
    let all = live("success");
    assert!(
        all.log.contains("website shows it too") && all.log.contains("close"),
        "{all:?}"
    );

    rig.fixture(
        "issues_3_comments",
        &json!([{"user": {"login": "github-actions[bot]"}, "body": "<!-- lampkey-preset live effect/harbour-road all -->"}]),
    );
    assert!(!live("success").log.contains("comment:"));
    rig.issue(|i| i["state"] = "closed".into());
    let closed = live("success");
    assert!(
        closed.log.contains("label +published") && !closed.log.contains("comment:"),
        "{closed:?}"
    );
}

/// The script of the step `id:` of a workflow, for the steps that are not files: they run without a checkout of the
/// scripts.
fn inline(workflow: &str, step: &str) -> String {
    let yaml = fs::read_to_string(root().join(".github/workflows").join(workflow)).unwrap();
    let lines: Vec<&str> = yaml.lines().collect();
    let id = lines
        .iter()
        .position(|l| l.trim() == format!("id: {step}"))
        .unwrap();
    let run = id
        + lines[id..]
            .iter()
            .position(|l| l.trim() == "run: |")
            .unwrap()
        + 1;
    let indent = lines[run].len() - lines[run].trim_start().len();
    lines[run..]
        .iter()
        .take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() >= indent)
        .map(|l| l.get(indent..).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_person_and_everyone_together_get_so_many_checks_a_day() {
    let Some(rig) = Rig::new() else { return };
    let script = rig.path("gate.sh");
    fs::write(&script, inline("preset-check.yml", "limit")).unwrap();
    // `runs`: who started the runs of the last day, how often. `older`: issues of the author that wait.
    let count = |runs: &[(&str, usize)], older: usize| {
        let runs: Vec<Value> = runs
            .iter()
            .flat_map(|&(who, n)| {
                std::iter::repeat_n(json!({"conclusion": "success", "actor": {"login": who}}), n)
            })
            // Neither a run that was skipped nor the one of closing an issue checked anything.
            .chain(std::iter::repeat_n(json!({"conclusion": "skipped", "actor": {"login": "mika"}}), 50))
            .chain(std::iter::repeat_n(
                json!({"conclusion": "success", "display_title": "preset-check closed #2", "actor": {"login": "mika"}}),
                50,
            ))
            .collect();
        rig.fixture(
            "actions_workflows_preset-check.yml_runs",
            &json!({ "workflow_runs": runs }),
        );
        let mut issues: Vec<Value> = (0..older)
            .map(|_| json!({"number": 1, "labels": [], "body": "### Preset\n"}))
            .collect();
        issues.push(
            json!({"number": 2, "labels": [{"name": "preset"}, {"name": "published"}], "body": ""}),
        );
        issues.push(json!({"number": 3, "labels": [{"name": "preset"}], "body": "### Preset\n"}));
        rig.fixture("issues", &Value::Array(issues));
        rig.step(&script, &[("ACTOR", "mika"), ("AUTHOR", "mika")])
    };
    let goes = |step: &Step| step.out.get("go").map(String::as_str) == Some("true");
    rig.fails("issues_3_labels_approved", 404);

    let within = count(&[("mika", 10), ("other", 40)], 2);
    assert!(within.ok && goes(&within), "{within:?}");
    assert!(!within.log.contains("comment:"));
    // One person's thousand runs do not use up the day of the others.
    assert!(goes(&count(&[("loud", 1000), ("mika", 10)], 0)));
    for (what, step, why) in [
        ("own", count(&[("mika", 11)], 0), "10 checks in a day"),
        (
            "everyone",
            count(
                &[
                    ("a", 10),
                    ("b", 10),
                    ("c", 10),
                    ("d", 10),
                    ("e", 10),
                    ("f", 10),
                    ("mika", 1),
                ],
                0,
            ),
            "60 presets in a day",
        ),
        ("waiting", count(&[("mika", 1)], 3), "3 presets waiting"),
    ] {
        assert!(step.ok && !goes(&step), "{what}: {step:?}");
        assert!(
            step.log.contains(why) && step.log.contains("label +needs-fix"),
            "{what}: {step:?}"
        );
    }
    rig.fixture(
        "issues_3_comments",
        &json!([{"user": {"login": "github-actions[bot]"}, "body": "<!-- lampkey-preset limit -->\nno"}]),
    );
    assert!(!count(&[("mika", 11)], 0).log.contains("comment:"));
    rig.fails("issues_3_labels_checked", 500);
    let down = count(&[("mika", 1)], 0);
    assert!(!down.ok && !goes(&down), "{down:?}");
}

#[test]
fn the_index_is_pushed_onto_the_commit_it_was_built_from_or_not_at_all() {
    let Some(rig) = Rig::new() else { return };
    let empty = |list: &str| format!("{{\"schema\":1,\"{list}\":[]}}");
    rig.commit("work", "presets/index.json", "{}", "presets index");
    rig.commit("work", "switches/index.json", "{}", "switches index");
    let built = rig.git("work", &["rev-parse", "HEAD"]);
    fs::create_dir_all(rig.path("temp/index")).unwrap();
    for list in ["presets", "switches"] {
        fs::write(rig.path(&format!("temp/index/{list}.json")), empty(list)).unwrap();
    }
    let script = rig.path("push.sh");
    fs::write(&script, inline("index-once.yml", "push")).unwrap();
    let push = || rig.step(&script, &[("BUILT", &built)]);

    rig.commit("work", "presets/effect/meanwhile.json", "{}", "meanwhile");
    rig.git("work", &["checkout", "-q", &built]);
    let moved = push();
    assert!(moved.ok, "{moved:?}");
    assert_eq!(
        moved.out.get("moved").map(String::as_str),
        Some("true"),
        "{moved:?}"
    );
    assert_eq!(rig.main_log()[0], "meanwhile");

    rig.git("origin.git", &["update-ref", "refs/heads/main", &built]);
    rig.git("work", &["checkout", "-q", "-f", &built]);
    let pushed = push();
    assert!(pushed.ok && pushed.out.is_empty(), "{pushed:?}");
    assert_eq!(
        rig.main_log()[0],
        "chore: update presets and switches index.json"
    );

    fs::write(rig.path("temp/index/more.json"), "{}").unwrap();
    assert!(!push().ok);
}
