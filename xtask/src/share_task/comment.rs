//! The bot's answers. Everything that comes from the issue goes into a code block that its own text cannot close: no
//! mention, link, picture or markup of a stranger takes effect in a comment of the bot.

use led_core::{preset::Motion, preset_index::sha256_hex, text::is_invisible};

use super::{approval::marker, review::Accepted};

/// A GitHub comment holds 65,536 characters; a longer preset file is only in the run's files.
const MAX_QUOTED: usize = 30_000;
const MAX_REASON: usize = 2_000;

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

/// The answer to a preset that passed. `not_published` says why an approval did not publish it.
pub fn passed(accepted: &Accepted, not_published: Option<&str>) -> String {
    let preset = &accepted.preset;
    let meta = &preset.meta;
    let tags = meta.tags.join(", ");
    let words = format!(
        "name:        {}\nauthor:      {}\ndescription: {}\ntags:        {}",
        preset.name,
        meta.author.as_deref().unwrap_or("(none)"),
        meta.description
            .as_deref()
            .unwrap_or("(none)")
            .replace('\n', "\n             "),
        if tags.is_empty() { "(none)" } else { &tags },
    );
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
    let lead = match not_published {
        Some(why) => format!(
            "**Not published:** {why}. This is the preset as it is now. Look at it again, then add `approved` again."
        ),
        None => "The preset passed the checks. A person looks at it next, and nothing else is needed from you. If you \
                 edit it, it is checked again."
            .into(),
    };
    format!(
        "{}\n{lead}\n\n{}\n\nIt {moves}. It would be added as `{}`.\n\n**For the owner:** `preview.svg` in the files \
         below is a picture of it. To try it on a keyboard, save the preset file as a `.json` file and import it in \
         Lampkey. To publish it, add the label `approved`.\n\n{file}\n",
        marker(Some(&sha256_hex(&accepted.file))),
        quoted("text", &words, MAX_REASON),
        accepted.id,
    )
}

/// The answer to a preset that did not pass.
pub fn refused(reason: &str) -> String {
    format!(
        "{}\nThe preset did not pass the check. Edit the text of the issue (the `...` menu above it, then Edit) and it \
         is checked again.\n\n{}\n",
        marker(None),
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

    #[test]
    fn words_of_a_stranger_stay_inside_code_blocks() {
        let hostile = WAVE.replace(
            "\"author\":\"mika\"",
            r#""author":"@everyone","description":"```\n@root <img src=x>\n# big""#,
        );
        let accepted = review(&body(&hostile), Vec::new()).unwrap();
        let comment = passed(&accepted, None);
        let shown = outside_code(&comment);
        for word in ["@everyone", "@root", "<img", "# big"] {
            assert!(
                comment.contains(word) && !shown.contains(word),
                "{word}: {comment}"
            );
        }
        assert!(shown.contains("</details>"), "the blocks closed: {comment}");
    }

    #[test]
    fn a_reason_is_quoted_cut_and_cannot_close_its_block() {
        let comment = refused(&format!(
            "unknown variant ````\n@root {}\u{202E}",
            "x".repeat(9000)
        ));
        assert!(!outside_code(&comment).contains("@root"), "{comment}");
        assert!(comment.len() < 3000 && !comment.contains('\u{202E}'));
        assert!(comment.starts_with("<!-- lampkey-preset refused -->\n"));
    }
}
