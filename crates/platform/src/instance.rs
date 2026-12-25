//! Debug aid: `LED_SETTER_INSTANCE=name` gives the daemon its own instance lock, pipe and state dirs (`paths`),
//! so a build under test can run beside an installed one. Unset, there is one daemon per user session.

const VAR: &str = "LED_SETTER_INSTANCE";
const MAX_CHARS: usize = 32;

/// The instance label from the environment; `None` when unset, empty or not `[A-Za-z0-9_-]`.
pub fn label() -> Option<String> {
    parse(std::env::var(VAR).ok()?)
}

/// `base` for the real daemon, `base-<label>` for a labelled one. Names that outsiders look up (the installer finds
/// the daemon's window by class) stay unchanged unlabelled and never match a test daemon.
pub fn scoped(base: &str) -> String {
    scoped_with(base, label().as_deref())
}

pub(crate) fn scoped_with(base: &str, label: Option<&str>) -> String {
    match label {
        Some(label) => format!("{base}-{label}"),
        None => base.to_owned(),
    }
}

fn parse(value: String) -> Option<String> {
    let ok = !value.is_empty()
        && value.chars().count() <= MAX_CHARS
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_names_gain_the_label_only_when_there_is_one() {
        assert_eq!(scoped_with("led-setter-x", None), "led-setter-x");
        assert_eq!(scoped_with("led-setter-x", Some("dev")), "led-setter-x-dev");
    }

    #[test]
    fn only_short_plain_names_count() {
        assert_eq!(parse("dev-1".into()).as_deref(), Some("dev-1"));
        assert_eq!(parse(String::new()), None);
        assert_eq!(parse("a b".into()), None);
        assert_eq!(parse("..\\x".into()), None);
        assert_eq!(parse("x".repeat(33)), None);
    }
}
