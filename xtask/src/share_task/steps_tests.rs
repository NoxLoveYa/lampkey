//! The shell steps of the preset bot's workflows (`.github/scripts/preset`, and those inside the workflows), run with
//! bash against a fake `gh` and a git repository of their own. They run on Ubuntu; here they need Git's bash and `jq`,
//! and macOS has neither the `stat` nor the `date` they use.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use led_core::preset_index::sha256_hex;
use serde_json::{Value, json};

/// Answers `gh api` from the files of `$GH_FIXTURES` (`<path without repos/o/r/, / as _>`, `….error` for a failure,
/// `….then` for a script that runs as it is asked), writes down in `log` what would be changed and in `asked` what
/// was read.
const FAKE_GH: &str = r#"#!/usr/bin/env bash
set -euo pipefail
log() { printf '%s\n' "$*" >> "$GH_FIXTURES/log"; }
asked_too() { if [[ -f $GH_FIXTURES/$1.then ]]; then bash "$GH_FIXTURES/$1.then"; fi; }
if [[ $1 == issue ]]; then
  verb=$2
  shift 3
  case $verb in
    comment) if [[ $1 == --body-file ]]; then log "comment: $(cat "$2")"; else log "comment: $2"; fi; asked_too issues_3_comments ;;
    edit) log "label +$2" ;;
    close) log close ;;
  esac
  exit 0
fi
shift
method=GET path= filter= body=
while (($#)); do
  case $1 in
    -X) method=$2; shift ;;
    --jq) filter=$2; shift ;;
    -F) if [[ $2 == body=@* ]]; then body=${2#body=@}; fi; shift ;;
    -f | -H) shift ;;
    repos/*) path=${1#repos/o/r/} ;;
    graphql) path=graphql ;;
  esac
  shift
done
name=${path%%\?*}
name=${name//\//_}
if [[ -f $GH_FIXTURES/$name.error ]]; then
  echo "gh: no (HTTP $(cat "$GH_FIXTURES/$name.error"))" >&2
  exit 1
fi
if [[ $method == DELETE ]]; then
  if [[ $path == */labels/* ]]; then log "label -${path##*/}"; else log "delete $path"; fi
  exit 0
fi
# A comment posted by the API: its id is all a step asks of the answer.
if [[ -n $body ]]; then log "comment: $(cat "$body")"; asked_too "$name"; echo 99; exit 0; fi
printf '%s\n' "$name" >> "$GH_FIXTURES/asked"
asked_too "$name"
test -f "$GH_FIXTURES/$name" || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
if [[ -n $filter ]]; then jq -r "$filter" "$GH_FIXTURES/$name"
else cat "$GH_FIXTURES/$name"
fi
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

/// What a step did: whether it ended well, its outputs, what it changed on GitHub and what it printed.
#[derive(Debug)]
#[expect(dead_code, reason = "`stderr` is shown when a test fails")]
struct Step {
    ok: bool,
    out: BTreeMap<String, String>,
    log: String,
    said: String,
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
        rig.approve(PRESET);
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
            "id": 7, "node_id": "I_7", "number": 3, "body": BODY, "state": "open", "locked": false, "labels": [{"name": "preset"}],
            "repository_url": "https://api.github.com/repos/o/r", "user": {"login": "mika"},
        });
        edit(&mut issue);
        self.fixture("issues_3", &issue);
    }

    /// The comment as the API gives it now.
    fn comment(&self, edit: impl FnOnce(&mut Value)) {
        let mut comment = approval(PRESET);
        edit(&mut comment);
        self.fixture("issues_comments_5", &comment);
    }

    /// A new comment that approves `preset`: the event of the run and what the API gives.
    fn approve(&self, preset: &str) {
        let event = json!({ "comment": approval(preset) });
        fs::write(self.path("event.json"), event.to_string()).unwrap();
        self.fixture("issues_comments_5", &event["comment"]);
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
        fs::write(self.path("gh/asked"), "").unwrap();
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
            .env("GITHUB_EVENT_PATH", slashed(&self.path("event.json")))
            .envs([
                ("GH_TOKEN", "x"),
                ("GH_REPO", "o/r"),
                ("NUMBER", "3"),
                ("ISSUE_ID", "7"),
                ("COMMENT", "5"),
                ("BASE", base.as_str()),
                ("GITHUB_RUN_ID", "9"),
                ("GITHUB_EVENT_NAME", "issues"),
                ("GITHUB_REPOSITORY", "o/r"),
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
            said: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn script(&self, name: &str, more: &[(&str, &str)]) -> Step {
        self.step(&root().join(".github/scripts/preset").join(name), more)
    }

    /// From here on the steps' `git verb` fails; `None` mends it.
    fn break_git(&self, verb: Option<&str>) {
        let Some(verb) = verb else {
            fs::remove_file(self.path("bin/git")).unwrap();
            return;
        };
        let found = Command::new(&self.bash)
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        let git = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        self.tool(
            "git",
            &format!(
                "#!/usr/bin/env bash\n[[ \" $* \" != *\" {verb} \"* ]] || {{ echo 'git: broken' >&2; exit 128; }}\n\
                 exec '{git}' \"$@\"\n"
            ),
        );
    }

    fn result(step: &Step) -> &str {
        step.out.get("result").map_or("", String::as_str)
    }
}

const SUBJECT: &str = "feat: the shared preset harbour-road (#3)";

/// The owner's approval of `preset`, the comment 5 of the issue.
fn approval(preset: &str) -> Value {
    json!({
        "id": 5, "body": format!("/approve {}", sha256_hex(preset.as_bytes())), "created_at": AT, "updated_at": AT,
        "issue_url": "https://api.github.com/repos/o/r/issues/3", "performed_via_github_app": null,
        "user": {"login": "owner", "id": 1, "type": "User"},
    })
}

#[test]
fn an_approval_commits_once_and_a_run_after_it_goes_on_from_the_record() {
    let Some(rig) = Rig::new() else { return };
    let base = rig.git("work", &["rev-parse", "HEAD"]);
    let before = rig.script("published.sh", &[]);
    assert!(before.ok && before.out.is_empty(), "{before:?}");

    let first = rig.script("publish.sh", &[]);
    assert!(first.ok, "{first:?}");
    assert_eq!(Rig::result(&first), "published", "{first:?}");
    let asked = fs::read_to_string(rig.path("gh/asked")).unwrap();
    let asked: Vec<&str> = asked.lines().collect();
    assert_eq!(
        asked[asked.len() - 3..],
        [
            "issues_comments_5",
            "collaborators_owner_permission",
            "issues_3"
        ]
    );
    assert_eq!(first.out["id"], "effect/harbour-road");
    assert_eq!(first.out["sha"], sha256_hex(PRESET.as_bytes()));
    assert_eq!(rig.main_log(), [SUBJECT, "first"]);
    assert_eq!(
        rig.git(
            "origin.git",
            &["show", "main:presets/effect/harbour-road.json"]
        ),
        PRESET.trim()
    );
    let record = rig.git("origin.git", &["log", "-1", "--format=%(trailers)", "main"]);
    for line in [
        "Preset-Issue: 7",
        "Preset-Approval: 5",
        "Preset-Path: presets/effect/harbour-road.json",
        &format!("Preset-SHA256: {}", sha256_hex(PRESET.as_bytes())),
    ] {
        assert!(record.contains(line), "{line}: {record}");
    }

    // The job that pushed died before it said so, the comment is deleted and the issue closed by then.
    rig.git("work", &["checkout", "-q", &base]);
    rig.issue(|i| i["state"] = "closed".into());
    rig.fails("issues_comments_5", 404);
    let again = rig.script("publish.sh", &[("BASE", &base)]);
    assert_eq!(
        (Rig::result(&again), again.out["id"].as_str()),
        ("published", "effect/harbour-road"),
        "{again:?}"
    );
    let found = rig.script("published.sh", &[]);
    assert_eq!(found.out["id"], "effect/harbour-road", "{found:?}");
    assert_eq!(found.out["sha"], sha256_hex(PRESET.as_bytes()));
    assert_eq!(rig.main_log().len(), 2);
}

#[test]
fn an_issue_publishes_one_preset() {
    let Some(rig) = Rig::new() else { return };
    assert_eq!(Rig::result(&rig.script("publish.sh", &[])), "published");
    let other = PRESET.replace("Harbour road", "Other road");
    rig.checked("passed", &other, "other-road");
    rig.approve(&other);
    let step = rig.script("publish.sh", &[]);
    assert_eq!(step.out["id"], "effect/harbour-road", "{step:?}");
    assert_eq!(rig.main_log().len(), 2);
}

#[test]
fn a_preset_removed_or_changed_later_is_not_put_back_or_called_live() {
    for text in [None, Some("{}")] {
        let Some(rig) = Rig::new() else { return };
        assert_eq!(Rig::result(&rig.script("publish.sh", &[])), "published");
        let path = "presets/effect/harbour-road.json";
        match text {
            None => {
                rig.git("work", &["rm", "-q", path]);
                rig.git("work", &["commit", "-q", "-m", "removed"]);
                rig.git("work", &["push", "-q", "origin", "HEAD:main"]);
            }
            Some(text) => rig.commit("work", path, text, "changed"),
        }
        let commits = rig.main_log().len();
        let found = rig.script("published.sh", &[]);
        assert_eq!(
            found.out.get("gone").map(String::as_str),
            Some("true"),
            "{found:?}"
        );
        assert!(!found.out.contains_key("id"), "{found:?}");
        let again = rig.script("publish.sh", &[]);
        assert_eq!(Rig::result(&again), "none", "{again:?}");
        assert_eq!(rig.main_log().len(), commits);
    }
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

/// A plain push would fast-forward a main that was taken back, and bring what was removed with it.
#[test]
fn a_main_taken_back_during_the_step_is_not_brought_forward() {
    let Some(rig) = Rig::new() else { return };
    let first = rig.git("work", &["rev-parse", "HEAD"]);
    rig.commit("work", "presets/effect/bad.json", "{}", "bad");
    let origin = slashed(&rig.path("origin.git"));
    let back = format!("git -C '{origin}' update-ref refs/heads/main {first}\n");
    fs::write(rig.path("gh/issues_3_events.then"), back).unwrap();
    let step = rig.script("publish.sh", &[]);
    assert!(step.ok, "{step:?}");
    assert_eq!(Rig::result(&step), "moved", "{step:?}");
    assert_eq!(rig.main_log(), ["first"]);
}

#[test]
fn what_takes_an_approval_back() {
    type Change = fn(&Rig);
    let changes: [(&str, Change); 17] = [
        ("a bot's comment", |r| {
            r.comment(|c| c["user"]["type"] = "Bot".into())
        }),
        ("through an app", |r| {
            r.comment(|c| c["performed_via_github_app"] = json!({"id": 1}))
        }),
        ("another comment than the one of the event", |r| {
            r.comment(|c| c["id"] = 6.into())
        }),
        ("another author than the one of the event", |r| {
            r.comment(|c| c["user"]["id"] = 2.into())
        }),
        ("another text than the one of the event", |r| {
            r.comment(|c| c["body"] = format!("{}\n", c["body"].as_str().unwrap()).into())
        }),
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
        ("another code", |r| r.approve("another preset")),
        ("comment deleted while the history is read", |r| {
            let gone = "printf 404 > \"$GH_FIXTURES/issues_comments_5.error\"\n";
            fs::write(r.path("gh/issues_3_events.then"), gone).unwrap();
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
    let script = rig.path("who.sh");
    fs::write(&script, inline("preset-publish.yml", "who")).unwrap();
    let ran = |sender: &str| rig.step(&script, &[("SENDER", sender)]);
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
    for body in [
        "/approve please".to_owned(),
        format!("/approve {}", "a".repeat(63)),
        format!("/approve {} thanks", "a".repeat(64)),
    ] {
        rig.comment(|c| c["body"] = body.into());
        let wrong = ran("owner");
        assert!(
            wrong.ok && wrong.out.is_empty() && wrong.log.contains("post the line"),
            "{wrong:?}"
        );
    }
    rig.fails("collaborators_owner_permission", 500);
    assert!(!ran("owner").ok);
}
#[test]
fn a_reply_goes_only_to_the_text_it_is_about() {
    let Some(rig) = Rig::new() else { return };
    let files = "https://github.com/o/r/actions/runs/1/artifacts/2";
    // As the timer's run knows the issue: by its node id.
    let reply = || rig.script("reply.sh", &[("ISSUE_ID", "I_7")]);
    let said = reply();
    assert!(said.ok, "{said:?}");
    for line in [
        "comment: what the check says",
        files,
        "label +preset,checked",
        "label -needs-fix",
    ] {
        assert!(said.log.contains(line), "{line}: {said:?}");
    }
    // Edited, or not to be read, once it was last read: the edit may be older than the answer, which no later run
    // would look behind.
    rig.issue(|i| i["body"] = "another text".into());
    fs::rename(rig.path("gh/issues_3"), rig.path("gh/edited")).unwrap();
    for meanwhile in [
        "cp \"$GH_FIXTURES/edited\" \"$GH_FIXTURES/issues_3\"\n",
        "printf 502 > \"$GH_FIXTURES/issues_3.error\"\n",
    ] {
        rig.issue(|_| {});
        // Once: as the answer is posted, not as the comments are read before it.
        let then = format!("if grep -q ^comment: \"$GH_FIXTURES/log\"; then {meanwhile}fi\n");
        fs::write(rig.path("gh/issues_3_comments.then"), then).unwrap();
        let late = reply();
        assert!(late.ok, "{late:?}");
        assert!(late.log.contains("delete issues/comments/99"), "{late:?}");
        assert!(!late.log.contains("label"), "{late:?}");
    }
    fs::remove_file(rig.path("gh/issues_3_comments.then")).unwrap();
    fs::remove_file(rig.path("gh/issues_3.error")).unwrap();
    // A run again after one that died before the labels finds its answer. A stranger's copy of it is not one.
    for (login, again) in [("github-actions[bot]", false), ("mika", true)] {
        let comment = json!({"user": {"login": login}, "body": format!("answer ({files})")});
        rig.fixture("issues_3_comments", &json!([comment]));
        let rerun = reply();
        assert_eq!(rerun.log.contains("comment:"), again, "{login}: {rerun:?}");
        assert!(rerun.log.contains("label +"), "{login}: {rerun:?}");
    }
    rig.fixture("issues_3_comments", &json!([]));
    rig.issue(|i| i["body"] = "another text".into());
    assert_eq!(reply().log, "");
    rig.issue(|i| i["state"] = "closed".into());
    assert_eq!(reply().log, "");
}

#[test]
fn a_long_thread_costs_a_reply_two_pages_of_it() {
    let Some(rig) = Rig::new() else { return };
    rig.issue(|i| i["comments"] = 5000.into());
    let step = rig.script("reply.sh", &[]);
    assert!(step.ok && step.log.contains("comment:"), "{step:?}");
    let asked = fs::read_to_string(rig.path("gh/asked")).unwrap();
    let pages = asked.lines().filter(|l| *l == "issues_3_comments").count();
    assert_eq!(pages, 2, "{asked}");
}

/// An issue as the lists of waiting.sh give it, opened at minute `opened`.
fn found(number: u64, author: &str, opened: u64, comments: &[Value]) -> Value {
    json!({
        "number": number, "id": format!("I_{number}"), "author": {"login": author}, "createdAt": minute(opened),
        "lastEditedAt": null, "locked": false, "labels": {"nodes": [{"name": "preset"}]},
        "comments": {"nodes": comments},
    })
}

fn minute(n: u64) -> String {
    format!("2026-12-30T10:{n:02}:00Z")
}

#[test]
fn a_run_takes_the_three_presets_that_wait_longest_one_an_author() {
    let Some(rig) = Rig::new() else { return };
    let by = |kind: &str, at| json!({"createdAt": minute(at), "author": {"__typename": kind, "login": "github-actions"}});
    let edited = |mut issue: Value, at| {
        issue["lastEditedAt"] = minute(at).into();
        issue
    };
    let with = |mut issue: Value, field: &str, value: Value| {
        issue[field] = value;
        issue
    };
    let old = json!([
        found(1, "ann", 1, &[]),
        found(2, "ann", 2, &[]),
        found(3, "bob", 3, &[by("Bot", 4)]),
        edited(found(4, "cid", 1, &[by("Bot", 5)]), 3),
        with(
            found(5, "dee", 1, &[]),
            "labels",
            json!({"nodes": [{"name": "published"}]})
        ),
        with(found(6, "eve", 1, &[]), "locked", true.into()),
        // Someone who calls themselves so is not the bot.
        found(8, "fay", 8, &[by("User", 9)]),
    ]);
    // Edited after the bot's answer, and a stranger's word since: it waits from the edit on.
    let again = edited(found(7, "gil", 0, &[by("Bot", 2), by("User", 8)]), 7);
    let new = json!([
        found(9, "hal", 9, &[]),
        found(8, "fay", 8, &[by("User", 9)]),
        again
    ]);
    // As the API gives them: `old` from the search, `new` from the repository's issues.
    let lists = |old: Value, new: Value| json!({"data": {"old": {"nodes": old}, "new": {"issues": {"nodes": new}}}});
    rig.fixture("graphql", &lists(old, new));
    let pick = |asked: &str| rig.script("waiting.sh", &[("ASKED", asked)]);
    let step = pick("");
    assert_eq!(
        step.out.get("issues").map(String::as_str),
        Some(r#"[{"number":1,"id":"I_1"},{"number":7,"id":"I_7"},{"number":8,"id":"I_8"}]"#),
        "{step:?}"
    );
    // Ann's second one and hal's wait too: another run is asked for.
    assert_eq!(step.out["more"], "true", "{step:?}");
    // By hand: that issue, whatever the lists say, and no run after it.
    let by_hand = pick("3");
    assert_eq!(
        by_hand.out.get("issues").map(String::as_str),
        Some(r#"[{"number":3,"id":"I_7"}]"#),
        "{by_hand:?}"
    );
    assert_eq!(by_hand.out["more"], "false", "{by_hand:?}");
    // Labelled, so answered once, and no answer among the comments given: it is older than all of them, and only an
    // edit since the oldest is known to be after it.
    let labelled = |number, author, label: &str| {
        let issue = found(number, author, 1, &[by("User", 5), by("User", 6)]);
        with(issue, "labels", json!({"nodes": [{"name": label}]}))
    };
    let buried = json!([
        labelled(1, "ann", "checked"),
        edited(labelled(2, "bob", "needs-fix"), 4),
        edited(labelled(3, "cid", "needs-fix"), 7),
    ]);
    rig.fixture("graphql", &lists(json!([]), buried));
    let thread = pick("");
    assert_eq!(
        thread.out.get("issues").map(String::as_str),
        Some(r#"[{"number":3,"id":"I_3"}]"#),
        "{thread:?}"
    );
    // All that waits is taken: no further run, or runs would follow one another for ever.
    assert_eq!(thread.out["more"], "false", "{thread:?}");
    rig.fails("graphql", 502);
    let down = pick("");
    assert!(!down.ok && down.out.is_empty(), "{down:?}");
}

#[test]
fn a_check_that_fails_is_answered_and_stops_no_other() {
    let Some(rig) = Rig::new() else { return };
    // cargo: fails for issue 5, passes the others, and has no token.
    rig.tool(
        "cargo",
        "#!/usr/bin/env bash\n[[ -z ${GH_TOKEN-} ]] || exit 3\nwhile [[ $1 != --event ]]; do shift; done\n\
         [[ $2 != *issue-5.json ]] || exit 101\nmkdir -p \"$4\" && echo passed > \"$4/report.json\"\n",
    );
    rig.fixture("issues_5", &json!({"body": "five"}));
    rig.fails("issues_9", 502);
    let out = slashed(&rig.path("temp/out"));
    let issues = r#"[{"number":9},{"number":5},{"number":3}]"#;
    let step = rig.script("check.sh", &[("ISSUES", issues), ("OUT", &out)]);
    assert!(step.ok, "{step:?}");
    let made = |file: &str| fs::read_to_string(rig.path("temp/out").join(file));
    assert_eq!(made("3/report.json").unwrap(), "passed\n", "{step:?}");
    let report: Value = serde_json::from_str(&made("5/report.json").unwrap()).unwrap();
    assert_eq!(
        report,
        json!({"status": "refused", "body_sha256": sha256_hex(b"five")})
    );
    assert!(
        made("5/comment.md")
            .unwrap()
            .contains("could not be checked")
    );
    // GitHub did not answer for 9: nothing is said of it, now or by the job that answers.
    assert!(!rig.path("temp/out/9").exists());
    let reply = rig.script("reply.sh", &[("IN", &format!("{out}/9"))]);
    assert!(reply.ok && reply.log.is_empty(), "{reply:?}");
}

/// Commits `text` as the preset with a record of issue 7, written and committed by the bot or by someone else.
fn record(rig: &Rig, (author, committer): (bool, bool), text: &str, more: &str) {
    let path = "presets/effect/harbour-road.json";
    let who = |bot: bool| match bot {
        true => (
            "github-actions[bot]",
            "41898282+github-actions[bot]@users.noreply.github.com",
        ),
        false => ("m", "m@example.com"),
    };
    fs::write(rig.path("work").join(path), text).unwrap();
    rig.git("work", &["add", "--", path]);
    let (name, email) = who(committer);
    let written = who(author);
    let trailers = format!(
        "Preset-Issue: 7\nPreset-Approval: 5\nPreset-Path: {path}\nPreset-SHA256: {}{more}",
        sha256_hex(text.as_bytes())
    );
    rig.git(
        "work",
        &[
            "-c",
            &format!("user.name={name}"),
            "-c",
            &format!("user.email={email}"),
            "commit",
            "-q",
            "--author",
            &format!("{} <{}>", written.0, written.1),
            "-m",
            "a preset",
            "-m",
            &trailers,
        ],
    );
    rig.git("work", &["push", "-q", "origin", "HEAD:main"]);
}

#[test]
fn only_the_bots_own_commit_on_main_is_a_record_and_there_is_one_at_most() {
    type Commit = fn(&Rig);
    let none: [(&str, Commit); 5] = [
        ("a rebased pull request", |r| {
            record(r, (true, false), PRESET, "")
        }),
        ("another author", |r| record(r, (false, true), PRESET, "")),
        ("a merged branch", |r| {
            let main = r.git("work", &["rev-parse", "HEAD"]);
            record(r, (true, true), PRESET, "");
            let side = r.git("work", &["rev-parse", "HEAD"]);
            r.git("work", &["reset", "-q", "--hard", &main]);
            r.git("work", &["merge", "-q", "--no-ff", "-m", "merge", &side]);
            r.git("work", &["push", "-q", "-f", "origin", "HEAD:main"]);
        }),
        ("a trailer twice", |r| {
            record(r, (true, true), PRESET, "\nPreset-Issue: 7")
        }),
        ("a file that was there", |r| {
            r.commit("work", "presets/effect/harbour-road.json", "{}", "there");
            record(r, (true, true), PRESET, "");
        }),
    ];
    for (what, commit) in none {
        let Some(rig) = Rig::new() else { return };
        commit(&rig);
        let step = rig.script("published.sh", &[]);
        assert!(step.ok && step.out.is_empty(), "{what}: {step:?}");
    }
    let Some(rig) = Rig::new() else { return };
    record(&rig, (true, true), PRESET, "");
    assert!(rig.script("published.sh", &[]).out.contains_key("id"));
    rig.git("work", &["rm", "-q", "presets/effect/harbour-road.json"]);
    rig.git("work", &["commit", "-q", "-m", "removed"]);
    record(&rig, (true, true), PRESET, "");
    let twice = rig.script("published.sh", &[]);
    assert!(!twice.ok && twice.out.is_empty(), "{twice:?}");
}

#[test]
fn a_git_that_fails_is_never_an_empty_answer() {
    let Some(rig) = Rig::new() else { return };
    rig.break_git(Some("rev-parse"));
    let step = rig.script("publish.sh", &[]);
    assert!(!step.ok && step.out.is_empty(), "not \"moved\": {step:?}");
    rig.break_git(None);
    assert_eq!(Rig::result(&rig.script("publish.sh", &[])), "published");
    for verb in ["log", "show", "diff-tree", "cat-file", "ls-tree"] {
        rig.break_git(Some(verb));
        let step = rig.script("published.sh", &[]);
        assert!(!step.ok && step.out.is_empty(), "{verb}: {step:?}");
    }
}

#[test]
fn a_notice_says_when_a_pull_request_brings_presets_and_changes_their_checker() {
    let Some(rig) = Rig::new() else { return };
    let script = rig.path("beside.sh");
    fs::write(&script, inline("ci.yml", "beside")).unwrap();
    let noticed = |file: &str| {
        fs::create_dir_all(rig.path("work").join(file).parent().unwrap()).unwrap();
        fs::write(rig.path("work").join(file), "{}").unwrap();
        rig.git("work", &["add", "-A"]);
        rig.git("work", &["commit", "-q", "-m", "more"]);
        let step = rig.step(&script, &[("BASE", "main")]);
        assert!(step.ok, "{step:?}");
        step.said.contains("::notice::")
    };
    assert!(!noticed("presets/effect/new.json"));
    assert!(noticed("xtask/src/lib.rs"));
}

#[test]
fn live_is_said_once_and_only_of_what_is_live() {
    let Some(rig) = Rig::new() else { return };
    let sha = sha256_hex(PRESET.as_bytes());
    let listed =
        |ids: Value| rig.fixture("contents_presets_index.json", &json!({ "presets": ids }));
    let file = |text: &str| {
        fs::write(
            rig.path("gh/contents_presets_effect_harbour-road.json"),
            text,
        )
        .unwrap();
    };
    let live = |site: &str| {
        let more = [
            ("ID", "effect/harbour-road"),
            ("SHA", sha.as_str()),
            ("SITE", site),
        ];
        rig.script("live.sh", &more)
    };
    let entry = |sha: &str| json!([{"id": "effect/harbour-road", "sha256": sha}]);

    // Removed or changed on main since: nothing is said, and nothing fails.
    listed(entry(&sha));
    let removed = live("success");
    assert!(removed.ok && removed.log.is_empty(), "{removed:?}");
    file("{}\n");
    let changed = live("success");
    assert!(changed.ok && changed.log.is_empty(), "{changed:?}");

    // The file is there and the list does not have it yet, or has another one of that name.
    file(PRESET);
    for list in [json!([]), entry(&"a".repeat(64))] {
        listed(list);
        let not_yet = live("success");
        assert!(!not_yet.ok && not_yet.log.is_empty(), "{not_yet:?}");
    }

    listed(entry(&sha));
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

/// A workflow as one line: without its comments, every run of blanks one space.
fn workflow(name: &str) -> String {
    let yaml = fs::read_to_string(root().join(".github/workflows").join(name)).unwrap();
    yaml.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// When an event of an issue is a reason to look: a preset's, open, and of an edit the text.
const LOOK: &str = "github.event_name != 'issues' || (contains(github.event.issue.labels.*.name, 'preset') \
    && github.event.issue.state == 'open' && (github.event.action != 'edited' || github.event.changes.body != null))";

/// A slip here shows only on GitHub, and there as presets answered twice, a run by hand dropped or a day's requests
/// used up.
#[test]
fn an_issue_event_starts_a_check_only_for_a_preset_and_never_beside_another() {
    let (nudge, check) = (workflow("preset-nudge.yml"), workflow("preset-check.yml"));
    assert!(nudge.contains(
        "on: issues: types: [opened, edited, reopened, unlocked] workflow_dispatch: permissions: {}"
    ));
    // The group of the runs that wait in one place, and the job that starts them: one condition, so that an event
    // that starts nothing takes no run's place. No `queue` and nothing cancelled: one running, one waiting.
    assert!(nudge.contains(&format!(
        "concurrency: group: >- ${{{{ ({LOOK}) && 'preset-nudge' || format('preset-nudge-not-{{0}}', \
         github.run_id) }}}} jobs: pause: if: >- {LOOK} runs-on:"
    )));
    // The one check at a time: the same group for the caller's job and for a run of preset-check itself, which takes
    // another one when it is called, or it would wait for itself.
    assert!(
        nudge.contains(
            "check: needs: pause concurrency: group: preset-check queue: max permissions:"
        )
    );
    assert!(nudge.contains("uses: ./.github/workflows/preset-check.yml"));
    assert!(check.contains(
        "concurrency: group: ${{ github.workflow == 'preset-check' && 'preset-check' || \
         format('preset-check-called-{0}', github.run_id) }} queue: max jobs:"
    ));
    assert!(
        check.starts_with("name: preset-check ")
            && check.contains("workflow_call: permissions: {}")
    );
    // Nothing of an event but that condition, in either.
    assert!(!nudge.replace(LOOK, "").contains("github.event."));
    assert!(!check.contains("github.event."));

    // The floor under the pace: the runs of an hour, and the timer's two, at 40 requests at most each.
    let after = nudge.split("- run: sleep ").nth(1).unwrap();
    let pause: u64 = after.split(' ').next().unwrap().parse().unwrap();
    assert!((3600 / pause + 1 + 2) * 40 <= 500, "{pause}");

    // GitHub refuses the whole run when a called job asks for more than the caller's job gives.
    let given = nudge.split("queue: max permissions: ").nth(1).unwrap();
    let given = given.split(" uses:").next().unwrap();
    for asks in check.split(" permissions: ").skip(2) {
        let mut words = asks.split(' ');
        while let (Some(scope), Some(level @ ("read" | "write"))) = (words.next(), words.next()) {
            assert!(
                given.contains(&format!("{scope} write"))
                    || level == "read" && given.contains(&format!("{scope} read")),
                "{scope} {level}: {given}"
            );
        }
    }
    // Asked for with the permission it needs, of the file that is there.
    assert!(check.contains("\"repos/$GH_REPO/actions/workflows/preset-nudge.yml/dispatches\""));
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
fn the_index_is_pushed_onto_the_head_it_was_built_from_or_not_at_all() {
    let Some(rig) = Rig::new() else { return };
    let empty = |list: &str| format!("{{\"schema\":1,\"{list}\":[]}}");
    let start = rig.git("work", &["rev-parse", "HEAD"]);
    rig.commit("work", "presets/index.json", "{}", "presets index");
    rig.commit("work", "switches/index.json", "{}", "switches index");
    let built = rig.git("work", &["rev-parse", "HEAD"]);
    let files = |text: &dyn Fn(&str) -> String| {
        fs::create_dir_all(rig.path("temp/index")).unwrap();
        for list in ["presets", "switches"] {
            fs::write(rig.path(&format!("temp/index/{list}.json")), text(list)).unwrap();
        }
    };
    files(&empty);
    let script = rig.path("push.sh");
    fs::write(&script, inline("index-once.yml", "push")).unwrap();
    let push = |base: &str| {
        rig.git("work", &["checkout", "-q", "-f", base]);
        rig.step(&script, &[("BUILT", base)])
    };
    let main_is = |commit: &str| {
        rig.git("origin.git", &["update-ref", "refs/heads/main", commit]);
    };
    let moved = |step: &Step| step.ok && step.out.get("moved").map(String::as_str) == Some("true");

    // main went on, or was taken back to an older commit: nothing is pushed.
    rig.commit("work", "presets/effect/meanwhile.json", "{}", "meanwhile");
    let ahead = push(&built);
    assert!(moved(&ahead), "{ahead:?}");
    assert_eq!(rig.main_log()[0], "meanwhile");
    main_is(&start);
    let back = push(&built);
    assert!(moved(&back), "{back:?}");
    assert_eq!(rig.main_log(), ["first"]);

    // Also when the files are as they were: the head that was built is no longer the head.
    rig.git("work", &["checkout", "-q", "-f", &built]);
    for list in ["presets", "switches"] {
        fs::write(rig.path(&format!("work/{list}/index.json")), empty(list)).unwrap();
    }
    rig.git("work", &["commit", "-q", "-am", "indexes as built"]);
    let current = rig.git("work", &["rev-parse", "HEAD"]);
    rig.git("work", &["push", "-q", "-f", "origin", "HEAD:main"]);
    let nothing = push(&current);
    assert!(nothing.ok && nothing.out.is_empty(), "{nothing:?}");
    main_is(&start);
    // A fetch that fails is not "up to date".
    rig.break_git(Some("fetch"));
    let blind = push(&current);
    assert!(!blind.ok && blind.out.is_empty(), "{blind:?}");
    rig.break_git(None);
    let stale = push(&current);
    assert!(moved(&stale), "{stale:?}");

    main_is(&built);
    let pushed = push(&built);
    assert!(pushed.ok && pushed.out.is_empty(), "{pushed:?}");
    assert_eq!(
        rig.main_log()[0],
        "chore: update presets and switches index.json"
    );
    assert_eq!(rig.git("origin.git", &["rev-parse", "main^"]), built);

    fs::write(rig.path("temp/index/more.json"), "{}").unwrap();
    assert!(!push(&built).ok);
}

#[test]
fn a_site_of_an_earlier_attempt_is_not_published_once_main_went_on() {
    let Some(rig) = Rig::new() else { return };
    let script = rig.path("fresh.sh");
    fs::write(&script, inline("pages.yml", "fresh")).unwrap();
    rig.fixture("commits_main", &json!({"sha": "new"}));
    let deploy = |built: &str, attempt: &str| {
        let env = [
            ("BUILT", built),
            ("ATTEMPT", attempt),
            ("GITHUB_RUN_ATTEMPT", "2"),
        ];
        rig.step(&script, &env)
    };
    assert!(deploy("old", "2").ok, "built in this attempt");
    assert!(deploy("new", "1").ok, "still the head");
    assert!(!deploy("old", "1").ok);
}
