//! The page Licences: a long text as lines, one row each.

/// Characters in a line. As many wide capitals as a licence has in a row fit the smallest window.
const LINE: usize = 88;

/// A line and whether it is the name of a work.
#[derive(Debug, PartialEq)]
pub(super) struct Line {
    pub text: String,
    pub heading: bool,
}

/// A line that begins with "# " is the name of a work, the lines under it are its licence. Lines longer than the page
/// are broken at a space.
pub(super) fn lines(text: &str) -> Vec<Line> {
    text.lines()
        .flat_map(|line| {
            let (text, heading) = match line.strip_prefix("# ") {
                Some(name) => (name, true),
                None => (line, false),
            };
            broken(text.trim_end())
                .into_iter()
                .map(move |text| Line { text, heading })
        })
        .collect()
}

fn broken(line: &str) -> Vec<String> {
    if line.chars().count() <= LINE {
        return vec![line.to_owned()];
    }
    let mut parts = vec![String::new()];
    let mut length = 0;
    for word in line.split_whitespace() {
        let word_length = word.chars().count();
        if length > 0 && length + 1 + word_length > LINE {
            parts.push(String::new());
            length = 0;
        }
        let last = parts.last_mut().expect("never empty");
        if length > 0 {
            last.push(' ');
            length += 1;
        }
        last.push_str(word);
        length += word_length;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_becomes_lines_and_names() {
        let line = |text: &str, heading| Line {
            text: text.into(),
            heading,
        };
        assert_eq!(
            lines("# slint 1.19\r\nGPL-3.0\n\n    1. Indented  \n#hash"),
            [
                line("slint 1.19", true),
                line("GPL-3.0", false),
                line("", false),
                line("    1. Indented", false),
                line("#hash", false),
            ]
        );
        assert!(lines("").is_empty());
    }

    #[test]
    fn a_long_line_is_broken_at_a_space_and_keeps_every_word() {
        let long = "liability é ".repeat(40);
        let parts = lines(&long);
        assert!(parts.len() > 4);
        assert!(parts.iter().all(|l| l.text.chars().count() <= LINE));
        let words: Vec<&str> = parts
            .iter()
            .flat_map(|l| l.text.split_whitespace())
            .collect();
        assert_eq!(words, long.split_whitespace().collect::<Vec<_>>());
        // A word longer than a line stays whole: a web address.
        let address = "x".repeat(LINE + 5);
        assert_eq!(lines(&format!("see {address} there")).len(), 3);
    }
}
