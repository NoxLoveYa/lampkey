//! The keyboard's colour slots: row times 22 plus column, so a layout's matrix cell names one.

use led_core::{Layout, Rgb};

pub const ROWS: u8 = 6;
pub const COLS: u8 = 22;
pub const SLOTS: usize = ROWS as usize * COLS as usize;

/// A frame of `layout` as slot colours. Slots no key of the layout has stay dark.
pub fn from_frame(layout: &Layout, frame: &[Rgb]) -> [Rgb; SLOTS] {
    let mut slots = [Rgb::BLACK; SLOTS];
    for (key, &colour) in layout.keys.iter().zip(frame) {
        let (row, col) = key.matrix;
        let slot = usize::from(row) * usize::from(COLS) + usize::from(col);
        if col < COLS
            && let Some(to) = slots.get_mut(slot)
        {
            *to = colour;
        }
    }
    slots
}
