//! The issue of a run and the body the form `share-preset.yml` makes. Both are written by a stranger:
//! the size is checked before anything is parsed, and nothing here reaches a shell, a path or a command.

use std::{fs::File, io::Read, path::Path};

use serde_json::Value;

/// Far above an issue of GitHub's longest body, twice (an edit event carries the old one too).
pub const EVENT_LIMIT: u64 = 2 * 1024 * 1024;

/// The sentence beside the box of the form, the whole of it: what a person agrees to.
pub const CC0_SENTENCE: &str = "I made this preset or may share it, and I release it under CC0, so everyone may use and change it.";

/// What the bot reads of an issue: from the event of a run, or as the API gives it.
#[derive(Debug)]
pub struct Issue {
    pub body: Option<String>,
    /// Who opened it.
    pub login: String,
    pub id: u64,
    pub state: String,
    pub locked: bool,
    pub labels: Vec<String>,
    pub repository_url: String,
    pub pull_request: bool,
}

impl Issue {
    pub fn text(&self) -> &str {
        self.body.as_deref().unwrap_or_default()
    }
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

/// A JSON file of at most [`EVENT_LIMIT`] bytes.
pub fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&read_capped(path, EVENT_LIMIT)?)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The issue of an `issues` event, or the issue itself.
pub fn read_issue(path: &Path) -> Result<Issue, String> {
    let file = read_json(path)?;
    let issue = if file["issue"].is_object() {
        &file["issue"]
    } else {
        &file
    };
    let text = |value: &Value| value.as_str().map(str::to_owned);
    Ok(Issue {
        body: text(&issue["body"]),
        login: text(&issue["user"]["login"]).unwrap_or_default(),
        id: issue["id"].as_u64().ok_or("the file holds no issue")?,
        state: text(&issue["state"]).unwrap_or_default(),
        locked: issue["locked"].as_bool().unwrap_or_default(),
        labels: issue["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| text(&l["name"]))
            .collect(),
        repository_url: text(&issue["repository_url"]).unwrap_or_default(),
        pull_request: !issue["pull_request"].is_null(),
    })
}

/// The two fields of the form.
#[derive(Debug, PartialEq)]
pub struct Form {
    /// The text of "Preset", without the code fence GitHub puts around it.
    pub preset: String,
    /// The box of "Licence" beside [`CC0_SENTENCE`] is ticked.
    pub cc0: bool,
}

/// Reads the body as GitHub writes a form: a `### Label` line, then the value.
pub fn read_form(body: &str) -> Form {
    let preset = section(body, "Preset").map(unfence).unwrap_or_default();
    // The one line under the heading that is not blank, from its first column: not in a code block, a quote or a
    // comment, and with nothing beside it that takes it back.
    let cc0 = section(body, "Licence").is_some_and(|lines| {
        let mut filled = lines.iter().filter(|l| !l.trim().is_empty());
        let (Some(line), None) = (filled.next(), filled.next()) else {
            return false;
        };
        ["- [x] ", "- [X] "]
            .iter()
            .any(|tick| line.trim_end().strip_prefix(tick) == Some(CC0_SENTENCE))
    });
    Form { preset, cc0 }
}

/// The fence a line opens or closes, as Markdown has it: three or more of ` or ~, after at most three spaces. Its
/// character, its length and whether nothing follows it.
fn fence_of(line: &str) -> Option<(char, usize, bool)> {
    let start = line.trim_start_matches(' ');
    let mark @ ('`' | '~') = start.chars().next()? else {
        return None;
    };
    let run = start.chars().take_while(|&c| c == mark).count();
    // Backticks with one more behind them on the line are text, as CommonMark has it.
    let text = mark == '`' && start[run..].contains(mark);
    (line.len() - start.len() <= 3 && run >= 3 && !text)
        .then(|| (mark, run, start.trim_end().len() == run))
}

/// `line` without what stands in an HTML comment, which nobody sees; `inside` says whether one is open, from line to
/// line. One that is never closed hides all that follows it.
fn seen(line: &str, inside: &mut bool) -> String {
    let (mut seen, mut rest) = (String::new(), line);
    while let Some((before, after)) = rest.split_once(if *inside { "-->" } else { "<!--" }) {
        if !*inside {
            seen.push_str(before);
        }
        (rest, *inside) = (after, !*inside);
    }
    if !*inside {
        seen.push_str(rest);
    }
    seen
}

/// The lines under the first heading `### name` that stands outside a code block, up to the next one that does, all as
/// a person sees them: what a comment hides is not there, and inside a code block `<!--` is text.
fn section(body: &str, name: &str) -> Option<Vec<String>> {
    // The fence of the code block the line is in: its character and length.
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    let mut found: Option<Vec<String>> = None;
    for line in body.lines() {
        let line = match fence {
            Some((open, length)) => {
                if fence_of(line).is_some_and(|(m, run, bare)| m == open && run >= length && bare) {
                    fence = None;
                }
                line.to_owned()
            }
            None => match fence_of(line).filter(|_| !comment) {
                Some((mark, run, _)) => {
                    fence = Some((mark, run));
                    line.to_owned()
                }
                None => {
                    let line = seen(line, &mut comment);
                    if let Some(heading) = line.strip_prefix("### ") {
                        if found.is_some() {
                            break;
                        }
                        if heading.trim() == name {
                            found = Some(Vec::new());
                        }
                        continue;
                    }
                    line
                }
            },
        };
        if let Some(lines) = &mut found {
            lines.push(line);
        }
    }
    found
}

/// The text without the blank lines and code fences around it (the form's, and one pasted along with the text).
fn unfence(lines: Vec<String>) -> String {
    // Narrows a slice: a body of thousands of blank lines or fences costs one pass.
    let mut lines = lines.as_slice();
    loop {
        let filled = |l: &String| !l.trim().is_empty();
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

    fn body() -> String {
        format!(
            "### Preset\r\n\r\n```json\r\n{{\"name\":\"a\"}}\r\n```\r\n\r\n### Licence\r\n\r\n- [X] {CC0_SENTENCE}"
        )
    }

    #[test]
    fn a_form_body_gives_the_preset_text_and_the_licence_box() {
        let form = read_form(&body());
        assert_eq!(form.preset, "{\"name\":\"a\"}");
        assert!(form.cc0);
    }

    #[test]
    fn only_the_whole_sentence_ticked_is_the_licence() {
        for bad in [
            body().replace("[X]", "[ ]"),
            body().replace(CC0_SENTENCE, "This is not CC0."),
            body().replace(
                "so everyone may use and change it.",
                "but I keep the rights.",
            ),
            body().replace("- [X] ", "- [X] Not true: "),
            body().replace("### Licence", "### Other"),
        ] {
            assert!(!read_form(&bad).cc0, "{bad}");
        }
    }

    #[test]
    fn the_licence_is_the_one_line_under_its_heading_and_in_no_code_block() {
        let ticked = format!("- [X] {CC0_SENTENCE}");
        for bad in [
            format!("{}\nNo, I keep all rights.", body()),
            format!("{}\n- [ ] {CC0_SENTENCE}", body()),
            body().replace(&ticked, &format!("    {ticked}")),
            body().replace(&ticked, &format!("> {ticked}")),
            body().replace(&ticked, &format!("```\n{ticked}\n```")),
            body().replace(&ticked, &format!("<!--\n{ticked}\n-->")),
            // The heading and the line in a block of tildes, or of an indented fence, that another heading ends.
            format!("~~~\n### Licence\n{ticked}\n### End\n~~~\n"),
            format!("  ```\n### Licence\n{ticked}\n### End\n  ```\n"),
            // Hidden in a comment that opens before the heading, also one that is never closed.
            format!("<!--\n### Licence\n{ticked}\n### End -->"),
            format!("Hello <!--\n\n### Licence\n{ticked}"),
            // Backticks with one more behind them are text, so the next fence opens the block; tildes are not.
            format!("``` a`b\n```\n### Licence\n{ticked}\n### End\n```\n"),
            format!("~~~ a`b\n### Licence\n{ticked}\n### End\n~~~\n"),
        ] {
            assert!(!read_form(&bad).cc0, "{bad}");
        }
        assert!(read_form(&format!("{}\n\n  \n", body())).cc0);
        // What can be seen beside a comment counts.
        assert!(read_form(&format!("{} <!-- ok -->\n<!--\nno\n-->", body())).cc0);
    }

    #[test]
    fn a_preset_nobody_sees_is_not_read_and_a_comment_mark_in_code_is_text() {
        let hidden = "<!--\n### Preset\n{\"hidden\":1}\n### X\n-->\n### Preset\n\n```\n{\"a\":\"<!--\"}\n```\n";
        assert_eq!(read_form(hidden).preset, "{\"a\":\"<!--\"}");
        assert_eq!(
            read_form("### Preset\n<!-- {} -->{\"b\":2}\n").preset,
            "{\"b\":2}"
        );
    }

    /// The form that people fill in asks for the same sentence.
    #[test]
    fn the_form_holds_the_sentence() {
        let form = include_str!("../../../.github/ISSUE_TEMPLATE/share-preset.yml");
        let labels: Vec<_> = form
            .lines()
            .filter_map(|l| l.trim().strip_prefix("- label: "))
            .collect();
        assert_eq!(labels, [CC0_SENTENCE]);
    }

    #[test]
    fn a_body_that_was_edited_by_hand() {
        // A ticked box inside the preset field is not the licence box.
        let inside = format!("### Preset\n\n```\n### Licence\n- [x] {CC0_SENTENCE}\n```\n");
        let form = read_form(&inside);
        assert!(!form.cc0);
        assert_eq!(form.preset, format!("### Licence\n- [x] {CC0_SENTENCE}"));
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
    fn an_issue_is_read_from_an_event_or_alone_and_refused_over_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("event.json");
        let issue = r#"{"id":7,"body":null,"state":"open","locked":false,"user":{"login":"mika"},"labels":[{"name":"preset"}]}"#;
        for file in [issue.to_owned(), format!("{{\"issue\":{issue}}}")] {
            std::fs::write(&path, file).unwrap();
            let read = read_issue(&path).unwrap();
            assert_eq!(
                (read.id, read.login.as_str(), read.pull_request),
                (7, "mika", false)
            );
            assert_eq!(read.labels, ["preset"]);
        }
        std::fs::write(&path, " ".repeat(EVENT_LIMIT as usize + 1)).unwrap();
        assert!(read_issue(&path).unwrap_err().contains("is over"));
    }
}
