//! The event file of a run and the issue body the form `share-preset.yml` makes. Both are written by a stranger:
//! the size is checked before anything is parsed, and nothing here reaches a shell, a path or a command.

use std::{fs::File, io::Read, path::Path};

use serde_json::Value;

/// Far above an issue of GitHub's longest body, twice (an edit event carries the old one too).
pub const EVENT_LIMIT: u64 = 2 * 1024 * 1024;

/// What the bot reads of the issue.
#[derive(Debug)]
pub struct Issue {
    pub body: Option<String>,
    /// For an approval, the time the label was added.
    pub updated_at: String,
}

/// A file of at most `limit` bytes as text.
pub fn read_capped(path: &Path, limit: u64) -> Result<String, String> {
    let read = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(read)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(read)?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} is over {limit} bytes", path.display()));
    }
    String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text", path.display()))
}

/// The issue of an `issues` event.
pub fn read_event(path: &Path) -> Result<Issue, String> {
    let event: Value = serde_json::from_str(&read_capped(path, EVENT_LIMIT)?)
        .map_err(|e| format!("the event file: {e}"))?;
    let text = |name: &str| event["issue"][name].as_str().map(str::to_owned);
    Ok(Issue {
        body: text("body"),
        updated_at: text("updated_at").ok_or("the event file has no issue")?,
    })
}

/// The two fields of the form.
#[derive(Debug, PartialEq)]
pub struct Form {
    /// The text of "Preset", without the code fence GitHub puts around it.
    pub preset: String,
    /// The CC0 box of "Licence" is ticked.
    pub cc0: bool,
}

/// Reads the body as GitHub writes a form: a `### Label` line, then the value.
pub fn read_form(body: &str) -> Form {
    let body = body.replace("\r\n", "\n");
    let preset = section(&body, "Preset").map(unfence).unwrap_or_default();
    let cc0 = section(&body, "Licence").is_some_and(|lines| {
        lines.iter().any(|line| {
            let line = line.trim();
            (line.starts_with("- [x]") || line.starts_with("- [X]")) && line.contains("CC0")
        })
    });
    Form { preset, cc0 }
}

/// The lines under the first heading `### name` that stands outside a code block, up to the next one that does.
fn section<'a>(body: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let mut fence = 0;
    let mut found: Option<Vec<&str>> = None;
    for line in body.lines() {
        if fence == 0 && line.starts_with("### ") {
            if found.is_some() {
                break;
            }
            if line[4..].trim() == name {
                found = Some(Vec::new());
            }
            continue;
        }
        let ticks = line.chars().take_while(|&c| c == '`').count();
        if fence == 0 && ticks >= 3 {
            fence = ticks;
        } else if fence > 0 && ticks >= fence && line.trim_end().len() == ticks {
            fence = 0;
        }
        if let Some(lines) = &mut found {
            lines.push(line);
        }
    }
    found
}

/// The text without the blank lines and code fences around it (the form's, and one pasted along with the text).
fn unfence(lines: Vec<&str>) -> String {
    // Narrows a slice: a body of thousands of blank lines or fences costs one pass.
    let mut lines = lines.as_slice();
    loop {
        let filled = |l: &&str| !l.trim().is_empty();
        let start = lines.iter().position(filled).unwrap_or(lines.len());
        let end = lines.iter().rposition(filled).map_or(start, |i| i + 1);
        match &lines[start..end] {
            [first, inside @ .., last] if first.starts_with("```") && last.starts_with("```") => {
                lines = inside;
            }
            text => return text.join("\n"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "### Preset\r\n\r\n```json\r\n{\"name\":\"a\"}\r\n```\r\n\r\n### Licence\r\n\r\n- [X] I made this and release it under CC0.";

    #[test]
    fn a_form_body_gives_the_preset_text_and_the_licence_box() {
        let form = read_form(BODY);
        assert_eq!(form.preset, "{\"name\":\"a\"}");
        assert!(form.cc0);
    }

    #[test]
    fn a_body_that_was_edited_by_hand() {
        assert!(!read_form(&BODY.replace("[X]", "[ ]")).cc0);
        // A ticked box inside the preset field is not the licence box.
        let inside = "### Preset\n\n```\n### Licence\n- [x] CC0\n```\n";
        let form = read_form(inside);
        assert!(!form.cc0);
        assert_eq!(form.preset, "### Licence\n- [x] CC0");
        // Fences pasted into the field, which GitHub fences again with more backticks.
        let twice = "### Preset\n\n````json\n```json\n{}\n```\n````\n";
        assert_eq!(read_form(twice).preset, "{}");
        // No fence at all, no section at all, an unclosed fence.
        assert_eq!(read_form("### Preset\n\n{}\n").preset, "{}");
        assert_eq!(
            read_form("hello"),
            Form {
                preset: String::new(),
                cc0: false
            }
        );
        assert_eq!(read_form("### Preset\n```\n{}").preset, "```\n{}");
    }

    #[test]
    fn the_event_is_refused_over_its_size_before_it_is_parsed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("event.json");
        let event = r#"{"issue":{"body":null,"updated_at":"2026-12-30T10:00:00Z","title":"x"}}"#;
        std::fs::write(&path, event).unwrap();
        assert_eq!(read_event(&path).unwrap().body, None);
        std::fs::write(&path, " ".repeat(EVENT_LIMIT as usize + 1)).unwrap();
        assert!(read_event(&path).unwrap_err().contains("is over"));
    }
}
