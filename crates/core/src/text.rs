//! Text rules shared by presets and switches: what free text may hold, and file name slugs.

/// Characters that change how text is drawn or hide inside it: the zero-width and direction marks
/// (U+200B to U+200F), the direction overrides (U+202A to U+202E, U+2066 to U+2069) and the byte order mark
/// (U+FEFF). Text from a downloaded file must not use them to disguise itself.
pub fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Free text: `min` to `max` characters, no control and no [`is_invisible`] characters, and not blank when
/// `min` is 1 or more.
pub fn valid_text(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.chars().count())
        && (min == 0 || !s.trim().is_empty())
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

/// Suffix that turns a name Windows keeps for devices into a file name that works there.
const DEVICE_SUFFIX: &str = "-file";

/// A name Windows keeps for devices: `nul.json` would not be a file there.
fn is_device_name(stem: &str) -> bool {
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| matches!(n.as_bytes(), [b'0'..=b'9']))
        })
}

/// A file name stem for `text`: lower-case letters and digits, every other run of characters one `-`, none at the
/// ends, cut to `max` (6 or more). Empty when nothing is left. A device name (`nul`, `com1`, ...) gets `-file`.
pub fn slug(text: &str, max: usize) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(max);
    let mut out = out.trim_matches('-').to_owned();
    if is_device_name(&out) {
        out.push_str(DEVICE_SUFFIX);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_refuses_control_and_invisible_characters_and_counts_characters() {
        assert!(valid_text("Magnetic Jade", 1, 64));
        assert!(valid_text("", 0, 64) && !valid_text("", 1, 64));
        assert!(
            valid_text("   ", 0, 64) && !valid_text("   ", 1, 64),
            "blank only with min 0"
        );
        assert!(valid_text(&"é".repeat(64), 1, 64) && !valid_text(&"é".repeat(65), 1, 64));
        for bad in [
            "a\nb",
            "a\u{0}b",
            "a\u{200B}b",
            "a\u{200C}b",
            "a\u{200D}b",
            "a\u{200E}b",
            "a\u{200F}b",
            "a\u{202A}b",
            "a\u{202E}b",
            "a\u{2066}b",
            "a\u{2069}b",
            "a\u{FEFF}b",
        ] {
            assert!(!valid_text(bad, 0, 64), "{bad:?}");
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Night shift!", 48), "night-shift");
        assert_eq!(slug("  --A  B-- ", 48), "a-b");
        assert_eq!(slug("My Switch (calibrated)", 48), "my-switch-calibrated");
        assert_eq!(slug("Ünï", 48), "n");
        assert_eq!(slug("???", 48), "");
        assert_eq!(slug("!!!", 48), "");
        assert_eq!(slug(&"a".repeat(60), 48).len(), 48);
        let long = slug(&"ab ".repeat(40), 48);
        assert!(long.len() <= 48 && !long.ends_with('-'), "{long}");
    }

    #[test]
    fn a_device_name_gets_a_suffix() {
        for (text, want) in [
            ("NUL", "nul-file"),
            ("Con", "con-file"),
            ("aux", "aux-file"),
            ("PRN", "prn-file"),
            ("COM1", "com1-file"),
            ("lpt9", "lpt9-file"),
            ("com0", "com0-file"),
            (" nul! ", "nul-file"),
            ("com", "com"),
            ("com10", "com10"),
            ("console", "console"),
            ("null", "null"),
            ("nul 2", "nul-2"),
        ] {
            assert_eq!(slug(text, 48), want, "{text}");
        }
    }
}
