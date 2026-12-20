//! Layouts as data, with no keyboard connected: the Wooting files embedded in `provider-wooting` and the generic
//! grids. The source of a key mapping and the picture of an online preset that is not downloaded use them.

use led_core::Layout;

/// The layout of the thumbnail of an online preset that names none (`docs/PRESETS.md` §3).
pub const REFERENCE: &str = "wooting/two-he-iso";

/// The layout with this id, or `None` when no build knows it.
pub fn load(id: &str) -> Option<Layout> {
    provider_wooting::models::load_layout(id).or_else(|| {
        let (rows, cols) = Layout::parse_generic_id(id)?;
        Some(Layout::generic_grid(rows, cols))
    })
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
