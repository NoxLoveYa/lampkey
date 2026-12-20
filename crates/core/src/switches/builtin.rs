//! The switch list shipped in the app: `switches/index.json` at build time (`docs/SWITCHES.md` A4.2).
//! The list the user sees until a newer online one arrives.

use std::sync::OnceLock;

use crate::switch_index::Index;

/// The text of the repo's `switches/index.json`. CI refuses a broken file; the bot keeps it fresh on `main`.
pub const BUILTIN_INDEX_JSON: &str = include_str!("../../../../switches/index.json");

/// The embedded list, parsed on first use.
///
/// # Panics
/// If `switches/index.json` is invalid: CI and the test below catch that before a build ships.
pub fn builtin_index() -> Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            Index::parse(BUILTIN_INDEX_JSON).expect("switches/index.json is a valid switch index")
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::switches::file::Status;

    #[test]
    fn the_embedded_list_parses_validates_and_has_the_owners_switch() {
        let index = builtin_index();
        index.validate().unwrap();
        assert!(!index.switches.is_empty());
        let jade = index.find("gateron/magnetic-jade").unwrap();
        assert_eq!(
            (jade.status, jade.gains, jade.n),
            (Status::Unmeasured, None, 0)
        );
        assert_eq!(builtin_index(), index, "same list every call");
    }
}
