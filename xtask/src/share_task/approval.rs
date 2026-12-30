//! Ties the label `approved` to the text that was checked. The bot's answer to a check starts with a marker line that
//! holds the SHA-256 of the file it would publish; an approval counts when the file of the issue as it is now has
//! the hash of the newest marker.

use led_core::index_file::{is_lower_hex, unix_secs};
use serde_json::Value;

/// Only this account's comments carry markers: no user name can hold brackets.
const BOT: &str = "github-actions[bot]";

/// A newer version of a checked preset must have been up this long when it is approved, so that the one looked at
/// is the one published.
const SETTLE_SECONDS: u64 = 120;

/// One comment of the issue.
#[derive(Debug)]
pub struct Comment {
    pub user: String,
    pub body: String,
    pub created_at: String,
}

/// The comments as the workflow saves them, one `{user, body, created_at}` object per line. A comment of a deleted
/// account has no user.
pub fn parse_comments(lines: &str) -> Result<Vec<Comment>, String> {
    serde_json::Deserializer::from_str(lines)
        .into_iter::<Value>()
        .map(|value| {
            let value = value.map_err(|e| format!("the comments file: {e}"))?;
            let text = |name: &str| value[name].as_str().unwrap_or_default().to_owned();
            Ok(Comment {
                user: text("user"),
                body: text("body"),
                created_at: text("created_at"),
            })
        })
        .collect()
}

const PASSED: &str = "<!-- lampkey-preset passed sha256=";
const REFUSED: &str = "<!-- lampkey-preset refused -->";
const END: &str = " -->";

/// The first line of an answer to a check.
pub fn marker(passed: Option<&str>) -> String {
    match passed {
        Some(sha256) => format!("{PASSED}{sha256}{END}"),
        None => REFUSED.to_owned(),
    }
}

/// `Some(Some(hash))` for a passed marker, `Some(None)` for a refused one. Only the first line is read: further down
/// an answer repeats words of the issue.
fn read_marker(comment: &Comment) -> Option<Option<&str>> {
    if comment.user != BOT {
        return None;
    }
    let first = comment.body.lines().next()?.trim_end();
    if first == REFUSED {
        return Some(None);
    }
    let hash = first.strip_prefix(PASSED)?.strip_suffix(END)?;
    is_lower_hex(hash, 64).then_some(Some(hash))
}

/// Whether an approval given at `approved_at` is one for the file with `sha256`.
pub fn approval(comments: &[Comment], sha256: &str, approved_at: &str) -> Result<(), String> {
    let answers: Vec<(Option<&str>, &str)> = comments
        .iter()
        .filter_map(|c| Some((read_marker(c)?, c.created_at.as_str())))
        .collect();
    let latest = answers.last().and_then(|(hash, _)| *hash);
    if latest != Some(sha256) {
        return Err("this is not the preset of the last check".into());
    }
    let changed = answers.iter().any(|(h, _)| h.is_some_and(|h| h != sha256));
    let first_shown = answers
        .iter()
        .find(|(h, _)| *h == Some(sha256))
        .and_then(|(_, at)| unix_secs(at));
    let settled = first_shown
        .zip(unix_secs(approved_at))
        .is_some_and(|(shown, approved)| approved.saturating_sub(shown) >= SETTLE_SECONDS);
    if changed && !settled {
        return Err("the preset changed moments before the approval".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn said(user: &str, body: String, minute: u8) -> Comment {
        Comment {
            user: user.into(),
            body,
            created_at: format!("2026-12-30T10:{minute:02}:00Z"),
        }
    }

    fn bot(hash: Option<&str>, minute: u8) -> Comment {
        said(BOT, format!("{}\r\ntext", marker(hash)), minute)
    }

    fn at(comments: &[Comment], minute: u8) -> Result<(), String> {
        approval(comments, A, &format!("2026-12-30T10:{minute:02}:00Z"))
    }

    #[test]
    fn only_the_newest_answer_of_the_bot_counts() {
        assert_eq!(at(&[bot(Some(A), 0)], 0), Ok(()));
        assert!(at(&[], 9).is_err(), "never checked");
        assert!(at(&[bot(Some(B), 0)], 9).is_err(), "edited since");
        assert!(at(&[bot(Some(A), 0), bot(Some(B), 1)], 9).is_err());
        assert!(at(&[bot(Some(A), 0), bot(None, 1)], 9).is_err());
        // A stranger's marker, and one the bot only quotes further down.
        let forged = said("mallory", marker(Some(A)), 1);
        assert!(at(&[bot(Some(B), 0), forged], 9).is_err());
        let quoted = said(BOT, format!("{}\n{}", marker(Some(B)), marker(Some(A))), 1);
        assert!(at(&[quoted], 9).is_err());
    }

    #[test]
    fn a_version_that_just_replaced_another_cannot_be_approved() {
        let swapped = [bot(Some(B), 0), bot(Some(A), 10)];
        assert!(at(&swapped, 11).is_err());
        assert_eq!(at(&swapped, 12), Ok(()));
        // Posted again with the same text, it still counts from the first time.
        let again = [bot(Some(B), 0), bot(Some(A), 1), bot(Some(A), 10)];
        assert_eq!(at(&again, 10), Ok(()));
    }

    #[test]
    fn comments_are_read_line_by_line() {
        let line = r#"{"user":"u","body":"b","created_at":"t"}"#;
        assert_eq!(
            parse_comments(&format!("{line}\n{line}\n")).unwrap().len(),
            2
        );
        assert_eq!(parse_comments("").unwrap().len(), 0);
        assert!(parse_comments("[").is_err());
    }
}
