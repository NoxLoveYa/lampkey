//! The bot's answers. Everything that comes from the issue goes into a code block that its own text cannot close: no
//! mention, link, picture or markup of a stranger takes effect in a comment of the bot.

use led_core::{
    preset::Motion,
    preset_index::sha256_hex,
    text::{is_emoji_selector, is_invisible, is_unseen},
};

use super::{approval, lookalike, review::Accepted};

/// A GitHub comment holds 65,536 characters; a longer preset file is only in the run's files.
const MAX_QUOTED: usize = 30_000;
const MAX_REASON: usize = 2_000;
/// Every text of a preset, escaped: 16 layer names and the description fit many times.
const MAX_TEXTS: usize = 16_000;

/// A code block holding `text`, cut to `max` characters, without control and invisible characters.
fn quoted(language: &str, text: &str, max: usize) -> String {
    let text: String = text
        .chars()
        .filter(|&c| c == '\n' || !(c.is_control() || is_invisible(c)))
        .take(max)
        .collect();
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(3.max(longest + 1));
    format!("{fence}{language}\n{}\n{fence}", text.trim_end())
}

/// A text as a quoted string, with every character that would not be seen written out.
fn escaped(text: &str) -> String {
    let quoted = serde_json::Value::from(text).to_string();
    quoted
        .chars()
        .map(|c| {
            if c.is_control()
                || is_unseen(c)
                || is_emoji_selector(c)
                || (c != ' ' && c.is_whitespace())
            {
                format!("\\u{{{:04X}}}", u32::from(c))
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Every text of the file, under the name the app shows it by, and what deserves a second look.
fn texts(accepted: &Accepted) -> (String, Vec<String>) {
    let preset = &accepted.preset;
    let meta = &preset.meta;
    let layout = preset.layout.as_ref();
    let mut fields: Vec<(String, Option<&str>)> = vec![
        ("name".into(), Some(&preset.name)),
        ("author".into(), meta.author.as_deref()),
        ("description".into(), meta.description.as_deref()),
    ];
    if meta.tags.is_empty() {
        fields.push(("tag".into(), None));
    }
    fields.extend(meta.tags.iter().map(|t| ("tag".into(), Some(t.as_str()))));
    fields.push(("made with".into(), meta.app.as_deref()));
    fields.push(("keyboard id".into(), layout.map(|l| l.id.as_str())));
    fields.push((
        "keyboard name".into(),
        layout.and_then(|l| l.name.as_deref()),
    ));
    fields.extend(preset.layers.iter().enumerate().map(|(i, layer)| {
        let name = Some(layer.name.as_str()).filter(|n| !n.is_empty());
        (format!("layer {} name", i + 1), name)
    }));
    let width = fields.iter().map(|f| f.0.len()).max().unwrap_or(0) + 1;
    let mut lines = Vec::new();
    let mut doubts = Vec::new();
    for (what, value) in fields {
        let said = value.map_or_else(|| "(none)".to_owned(), escaped);
        lines.push(format!("{:width$} {said}", format!("{what}:")));
        if let Some(doubt) = value.and_then(lookalike::doubt) {
            doubts.push(format!("The {what} {doubt}."));
        }
    }
    (lines.join("\n"), doubts)
}

/// What is said before the texts of a preset that passed.
#[derive(Clone, Copy)]
pub enum Lead<'a> {
    Review,
    /// The code of an approval is not the one of the preset as it is now.
    OtherCode(&'a str),
}

fn submitter(login: &str) -> String {
    let login: String = login
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '[' || *c == ']')
        .collect();
    format!(
        "Submitted by the GitHub account `{login}`. The author name below is what the preset says about itself: \
         nobody has checked it."
    )
}

/// The answer to a preset that passed: what it says, and the line that publishes this very version. `warning` is what
/// the owner should weigh first, in the bot's own Markdown.
pub fn passed(accepted: &Accepted, login: &str, lead: Lead, warning: Option<&str>) -> String {
    let preset = &accepted.preset;
    let moves = match preset.motion() {
        Motion::Still => "is still",
        Motion::Moves => "moves",
        Motion::Reacts => "reacts to typing",
    };
    let file = String::from_utf8_lossy(&accepted.file);
    let file = if file.len() <= MAX_QUOTED {
        format!(
            "<details><summary>Preset file</summary>\n\n{}\n\n</details>",
            quoted("json", &file, MAX_QUOTED)
        )
    } else {
        "The preset file is too long to show here: it is `preset.json` in the files below.".into()
    };
    let lead = match lead {
        Lead::Review => "The preset passed the checks. A person looks at it next, and nothing else is needed from you. \
                         If you edit it, it is checked again, usually within a few minutes; at busy times it can take \
                         some hours."
            .to_owned(),
        Lead::OtherCode(code) => format!(
            "**Not published:** the code `{code}` is not the one of the preset as it is now. Look at it again, then \
             post the line below."
        ),
    };
    let warning = warning.map_or_else(String::new, |w| format!("{w}\n\n"));
    let (texts, doubts) = texts(accepted);
    let doubts: String = doubts
        .iter()
        .map(|d| format!("\n**Look before you approve:** {d}"))
        .collect();
    let approve = approval::line(&sha256_hex(&accepted.file));
    format!(
        "{lead}\n\n{warning}{}\n\nEvery text of the preset:\n\n{}\n{doubts}\n\nIt {moves}. It would be added as `{}`.\n\n\
         **For the owner:** `preview.svg` in the files below is a picture of it. To try it on a keyboard, import \
         `preset.json` in Lampkey. To publish exactly this version, post this line alone, as a new comment:\n\n{}\n\n\
         {file}\n",
        submitter(login),
        quoted("text", &texts, MAX_TEXTS),
        accepted.id,
        quoted("text", &approve, MAX_REASON),
    )
}

/// The answer to a preset that did not pass.
pub fn refused(reason: &str) -> String {
    format!(
        "The preset did not pass the check. Edit the text of the issue (the `...` menu above it, then Edit) and it \
         is checked again, usually within a few minutes; at busy times it can take some hours.\n\n{}\n",
        quoted("text", reason, MAX_REASON)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share_task::review::{
        review,
        tests::{WAVE, body},
    };

    /// The parts of a comment that Markdown renders: what stands outside its code blocks.
    fn outside_code(comment: &str) -> String {
        let mut fence = 0;
        let mut out = String::new();
        for line in comment.lines() {
            let ticks = line.chars().take_while(|&c| c == '`').count();
            if fence == 0 && ticks >= 3 {
                fence = ticks;
            } else if fence > 0 && ticks >= fence && line.trim_end().len() == ticks {
                fence = 0;
            } else if fence == 0 {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    fn answer(preset: &str) -> (String, Accepted) {
        let accepted = review(&body(preset), Vec::new()).unwrap();
        (passed(&accepted, "mika-h", Lead::Review, None), accepted)
    }

    #[test]
    fn words_of_a_stranger_stay_inside_code_blocks() {
        let hostile = WAVE.replace(
            "\"author\":\"mika\"",
            r#""author":"@everyone","description":"```\n@root <img src=x>\n# big""#,
        );
        let hostile = hostile.replace("\"effect\":{", "\"name\":\"@layer\",\"effect\":{");
        let (comment, _) = answer(&hostile);
        let shown = outside_code(&comment);
        for word in ["@everyone", "@root", "<img", "# big", "@layer"] {
            assert!(
                comment.contains(word) && !shown.contains(word),
                "{word}: {comment}"
            );
        }
        assert!(shown.contains("</details>"), "the blocks closed: {comment}");
    }

    #[test]
    fn every_text_of_the_file_is_listed_and_the_submitter_stands_apart() {
        let painted = r##"{"schema":2,"name":"Night keys","brightness":1,
            "meta":{"author":"rr","description":"Two\nlines","tags":["calm","neon"],"app":"1.2.0"},
            "layout":{"id":"wooting/60he-ansi","name":"My 60"},
            "layers":[{"name":"Keys on top","effect":{"type":"paint","keys":{"KeyW":"#ffffff"}}},
                      {"effect":{"type":"static","colors":["#000020"]}}]}"##;
        let (comment, accepted) = answer(painted);
        for text in [
            "\"Night keys\"",
            "\"rr\"",
            "\"Two\\nlines\"",
            "\"calm\"",
            "\"neon\"",
            "\"1.2.0\"",
            "\"wooting/60he-ansi\"",
            "\"My 60\"",
            "layer 1 name:  \"Keys on top\"",
            "layer 2 name:  (none)",
            "Submitted by the GitHub account `mika-h`",
        ] {
            assert!(comment.contains(text), "{text}: {comment}");
        }
        let line = approval::line(&sha256_hex(&accepted.file));
        assert!(
            comment.contains(&format!("```text\n{line}\n```")),
            "{comment}"
        );
        assert!(!comment.contains("Look before you approve"));
    }

    #[test]
    fn what_looks_odd_is_said_and_unseen_characters_are_written_out() {
        let odd = WAVE.replace("Harbour road", "H\u{0430}rbour \u{2764}\u{FE0F}");
        let (comment, _) = answer(&odd);
        assert!(
            comment.contains("Look before you approve:** The name mixes writing systems"),
            "{comment}"
        );
        assert!(comment.contains("\\u{FE0F}"), "{comment}");
    }

    #[test]
    fn a_reason_is_quoted_cut_and_cannot_close_its_block() {
        let comment = refused(&format!(
            "unknown variant ````\n@root {}\u{202E}",
            "x".repeat(9000)
        ));
        assert!(!outside_code(&comment).contains("@root"), "{comment}");
        assert!(comment.len() < 3000 && !comment.contains('\u{202E}'));
    }
}
