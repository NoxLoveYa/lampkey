//! An approval is a comment of the owner, `/approve <code>`: the code is the SHA-256 of the file that was reviewed,
//! all 64 digits, so it names one version and nothing else. The submitter writes both sides of a swap, the preset
//! that is reviewed and the one to be slipped in, so the code has to stand a birthday search: 256 bits take 2^128
//! tries. The comment is copied, not typed.
//!
//! What must hold besides the code is here; the workflow asks GitHub the same again right before the push, and who
//! may write (`.github/scripts/preset/publish.sh`).

use std::path::Path;

use led_core::index_file::is_lower_hex;

use super::form::{Issue, read_json};

const COMMAND: &str = "/approve ";

/// The one comment that approves the file with `sha256`.
pub fn line(sha256: &str) -> String {
    format!("{COMMAND}{sha256}")
}

/// The code of a comment that is the approval line and nothing else.
pub fn code(body: &str) -> Option<&str> {
    let code = body.trim().strip_prefix(COMMAND)?;
    is_lower_hex(code, 64).then_some(code)
}

/// The comment that started a run, as the API gives it.
#[derive(Debug)]
pub struct Comment {
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    pub issue_url: String,
    /// Written by a person: an account of type `User`, not through an app.
    pub person: bool,
}

pub fn read_comment(path: &Path) -> Result<Comment, String> {
    let comment = read_json(path)?;
    let text = |name: &str| {
        comment[name]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("the comment has no {name}"))
    };
    Ok(Comment {
        body: text("body")?,
        created_at: text("created_at")?,
        updated_at: text("updated_at")?,
        issue_url: text("issue_url")?,
        person: comment["user"]["type"] == "User" && comment["performed_via_github_app"].is_null(),
    })
}

/// The code of `comment` when it may publish the preset of `issue`, else why it may not. `repo` is `owner/name`,
/// `issue_id` the id of the issue the comment was made on.
pub fn standing<'a>(
    issue: &Issue,
    comment: &'a Comment,
    repo: &str,
    issue_id: u64,
) -> Result<&'a str, &'static str> {
    let number = comment.issue_url.rsplit('/').next().unwrap_or_default();
    let here = format!("/repos/{repo}");
    if !issue.repository_url.ends_with(&here) || issue.id != issue_id {
        return Err("the issue is not this one of this repository");
    }
    if !comment
        .issue_url
        .ends_with(&format!("{here}/issues/{number}"))
    {
        return Err("the comment is not one of this repository");
    }
    if issue.pull_request {
        return Err("a pull request is not a preset");
    }
    if issue.state != "open" {
        return Err("the issue is closed");
    }
    if issue.locked {
        return Err("the issue is locked");
    }
    if issue.labels.iter().any(|l| l == "published") {
        return Err("the preset of this issue is published already");
    }
    if !comment.person {
        return Err("the comment is not a person's: an app or a bot approves nothing");
    }
    if comment.created_at != comment.updated_at {
        return Err("the comment was edited: post the line again, as a new comment");
    }
    code(&comment.body).ok_or("the comment is not the approval line and nothing else")
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn issue() -> Issue {
        Issue {
            body: None,
            login: "mika".into(),
            id: 7,
            state: "open".into(),
            locked: false,
            labels: vec!["preset".into(), "checked".into()],
            repository_url: "https://api.github.com/repos/o/r".into(),
            pull_request: false,
        }
    }

    fn comment() -> Comment {
        Comment {
            body: line(A),
            created_at: "2026-12-30T10:00:00Z".into(),
            updated_at: "2026-12-30T10:00:00Z".into(),
            issue_url: "https://api.github.com/repos/o/r/issues/3".into(),
            person: true,
        }
    }

    #[test]
    fn a_bot_or_an_app_is_no_person() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("comment.json");
        let person = |user: &str, app: &str| {
            let comment = format!(
                r#"{{"body":"x","created_at":"a","updated_at":"a","issue_url":"u","user":{{"type":"{user}"}},
                "performed_via_github_app":{app}}}"#
            );
            std::fs::write(&path, comment).unwrap();
            read_comment(&path).unwrap().person
        };
        assert!(person("User", "null"));
        assert!(!person("Bot", "null"));
        assert!(!person("User", r#"{"id":1}"#));
    }

    #[test]
    fn the_line_alone_is_a_code() {
        assert_eq!(code(&line(A)), Some(A));
        assert_eq!(code(&format!("\n{}\r\n", line(A))), Some(A));
        for bad in [
            "/approve".to_owned(),
            format!("/approve {}", &A[1..]),
            format!("/approve {A}0"),
            format!("/approve {}", A.to_uppercase()),
            format!("please {}", line(A)),
            format!("{} thanks", line(A)),
            format!("> {}", line(A)),
            format!("```\n{}\n```", line(A)),
        ] {
            assert_eq!(code(&bad), None, "{bad}");
        }
    }

    #[test]
    fn only_a_new_comment_on_an_open_issue_of_this_repository_stands() {
        assert_eq!(standing(&issue(), &comment(), "o/r", 7), Ok(A));
        type Edit = fn(&mut Issue, &mut Comment);
        let edits: [Edit; 9] = [
            |_, c| c.person = false,
            |i, _| i.state = "closed".into(),
            |i, _| i.locked = true,
            |i, _| i.labels.push("published".into()),
            |i, _| i.pull_request = true,
            // Transferred: the number now leads to another repository, or another issue.
            |i, _| i.repository_url = "https://api.github.com/repos/o/other".into(),
            |i, _| i.id = 8,
            |_, c| c.updated_at = "2026-12-30T10:00:01Z".into(),
            |_, c| c.issue_url = "https://api.github.com/repos/o/other/issues/3".into(),
        ];
        for (n, edit) in edits.iter().enumerate() {
            let (mut i, mut c) = (issue(), comment());
            edit(&mut i, &mut c);
            assert!(standing(&i, &c, "o/r", 7).is_err(), "edit {n}");
        }
    }
}
