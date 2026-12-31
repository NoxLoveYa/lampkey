//! Text that only looks like other text: Unicode's confusables (UTS 39, through `unicode-security`).

use led_core::text::{is_emoji_selector, is_unseen};
use unicode_security::{MixedScript, skeleton};

/// What `name` can be taken for: without spaces and unseen characters, each letter as the one it looks like, both as
/// written and in lower case (`I` looks like `l`, `i` does not).
fn shapes(name: &str) -> [String; 2] {
    let bare: String = name
        .chars()
        .filter(|&c| !(c.is_whitespace() || is_unseen(c) || is_emoji_selector(c)))
        .collect();
    [bare.clone(), bare.to_lowercase()].map(|s| skeleton(&s).collect::<String>().to_lowercase())
}

/// Whether a person could take `a` for `b`.
pub fn looks_like(a: &str, b: &str) -> bool {
    let b = shapes(b);
    shapes(a).iter().any(|shape| b.contains(shape))
}

/// Why `text` deserves a second look: it mixes writing systems, or holds characters from outside ASCII that pass for
/// ASCII letters or digits. `None` for ordinary text.
pub fn doubt(text: &str) -> Option<String> {
    let passes_for_ascii = |c: char| {
        !c.is_ascii() && skeleton(c.encode_utf8(&mut [0; 4])).all(|s| s.is_ascii_alphanumeric())
    };
    let mut odd: Vec<char> = text.chars().filter(|&c| passes_for_ascii(c)).collect();
    odd.sort_unstable();
    odd.dedup();
    let mixed = !text.is_single_script();
    if !mixed && odd.is_empty() {
        return None;
    }
    let mut said = Vec::new();
    if mixed {
        said.push("mixes writing systems".to_owned());
    }
    if !odd.is_empty() {
        let list: Vec<String> = odd
            .iter()
            .take(8)
            .map(|&c| format!("U+{:04X}", u32::from(c)))
            .collect();
        said.push(format!(
            "holds characters that pass for Latin ones ({})",
            list.join(", ")
        ));
    }
    Some(said.join(" and "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_only_look_alike() {
        for (a, b) in [
            ("Aurora", "Aurora"),
            // Cyrillic a and o, a Greek omicron.
            ("Aur\u{043E}r\u{0430}", "Aurora"),
            ("\u{0391}urora", "Aurora"),
            ("Au rora", "AURORA"),
            ("Iris", "lris"),
            ("Aur0ra", "AurOra"),
            ("Aurora\u{FE0F}", "Aurora"),
            ("rnoss", "moss"),
        ] {
            assert!(looks_like(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("Aurora", "Aurora 2"),
            ("Moss", "Mass"),
            ("\u{5149}", "\u{6C34}"),
        ] {
            assert!(!looks_like(a, b), "{a} {b}");
        }
    }

    #[test]
    fn only_odd_text_is_doubted() {
        for plain in [
            "Night shift, 2!",
            "Soir d'\u{e9}t\u{e9}",
            "\u{5149}\u{306e}\u{6d77}",
            "",
        ] {
            assert_eq!(doubt(plain), None, "{plain}");
        }
        let said = doubt("L\u{0430}mp").unwrap();
        assert!(said.contains("U+0430") && said.contains("mixes"), "{said}");
    }
}
