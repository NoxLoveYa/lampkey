//! Layouts as data, with no keyboard connected: the files embedded in the provider crates and the generic grids.
//! The source of a key mapping and the picture of an online preset that is not downloaded use them.

use led_core::Layout;

/// The layout of the thumbnail of an online preset that names none (`docs/PRESETS.md` §3).
pub const REFERENCE: &str = "wooting/two-he-iso";

/// The layout with this id, or `None` when no build knows it.
pub fn load(id: &str) -> Option<Layout> {
    provider_qwertykey::load_layout_or_generic(id)
        .or_else(|| provider_wooting::models::load_layout_or_generic(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_and_generic_ids_load_and_others_do_not() {
        assert!(load(REFERENCE).is_some_and(|l| !l.keys.is_empty()));
        assert_eq!(load("generic-2x3").map(|l| l.keys.len()), Some(6));
        assert!(load("nobody/never").is_none());
    }
}
