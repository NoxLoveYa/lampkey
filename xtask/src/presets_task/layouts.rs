//! Layouts as data: the Wooting files embedded in `provider-wooting` and the generic grids.

use led_core::Layout;

/// The layout of the thumbnail `frame` for a preset without a layout (`docs/PRESETS.md` §3).
pub const REFERENCE_LAYOUT: &str = "wooting/two-he-iso";

/// The layout with this id, or `None` when no build knows it.
pub fn load(id: &str) -> Option<Layout> {
    provider_wooting::models::load_layout(id).or_else(|| {
        let (rows, cols) = Layout::parse_generic_id(id)?;
        Some(Layout::generic_grid(rows, cols))
    })
}
