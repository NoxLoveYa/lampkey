//! Frame (layout key order) to the SDK's color buffer.

use led_core::{Layout, color::Rgb};

/// The SDK's fixed matrix: `array_set_full` always reads 6 rows x 21 columns, whatever the model.
pub const ROWS: usize = 6;
pub const COLS: usize = 21;
pub const BUF_LEN: usize = ROWS * COLS * 3;

pub type Buffer = [u8; BUF_LEN];

/// Puts each key's color in every cell it owns (its main cell and `extra_leds`; row-major, 3 bytes
/// per cell). Cells no key uses stay black. Cells outside the device's `max_rows x max_cols` matrix
/// are skipped, so a layout picked for the wrong model cannot write outside the buffer or past the
/// SDK's real LEDs. `frame` must have one color per key.
pub fn build(layout: &Layout, frame: &[Rgb], max_rows: u8, max_cols: u8) -> Buffer {
    debug_assert_eq!(frame.len(), layout.keys.len());
    let (rows, cols) = (
        usize::from(max_rows).min(ROWS),
        usize::from(max_cols).min(COLS),
    );
    let mut buf = [0u8; BUF_LEN];
    for (key, color) in layout.keys.iter().zip(frame) {
        for (row, col) in key.cells() {
            let (row, col) = (usize::from(row), usize::from(col));
            if row < rows && col < cols {
                let at = (row * COLS + col) * 3;
                buf[at..at + 3].copy_from_slice(&[color.r, color.g, color.b]);
            }
        }
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_land_in_their_cells_and_the_rest_is_black() {
        let layout = Layout::generic_grid(2, 3);
        let frame: Vec<Rgb> = (0..6).map(|i| Rgb::new(i + 1, 10 + i, 20 + i)).collect();
        let buf = build(&layout, &frame, 6, 14);
        for (i, key) in layout.keys.iter().enumerate() {
            let at = (usize::from(key.matrix.0) * COLS + usize::from(key.matrix.1)) * 3;
            assert_eq!(buf[at..at + 3], [i as u8 + 1, 10 + i as u8, 20 + i as u8]);
        }
        let lit = buf.iter().filter(|b| **b != 0).count();
        assert_eq!(lit, 6 * 3, "only the six used cells are non-black");
        // Row 1, col 0 sits one full SDK row (21 cells) after row 0, col 0.
        assert_eq!(buf[21 * 3], 4);
    }

    #[test]
    fn a_key_with_extra_leds_colors_all_its_cells_and_skips_those_outside() {
        let mut layout = Layout::generic_grid(1, 2);
        layout.keys[0].extra_leds = vec![(2, 3), (2, 4), (2, 9)];
        let frame = [Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)];
        let buf = build(&layout, &frame, 3, 5);
        let at = |row: usize, col: usize| (row * COLS + col) * 3;
        for (row, col) in [(0, 0), (2, 3), (2, 4)] {
            assert_eq!(
                buf[at(row, col)..at(row, col) + 3],
                [1, 2, 3],
                "{row},{col}"
            );
        }
        assert_eq!(buf[at(0, 1)..at(0, 1) + 3], [4, 5, 6]);
        // Cell (2, 9) is past the 5 columns of this device: nothing written there.
        assert_eq!(buf[at(2, 9)..at(2, 9) + 3], [0, 0, 0]);
        assert_eq!(buf.iter().filter(|b| **b != 0).count(), 4 * 3);
    }

    #[test]
    fn the_60he_plus_space_bar_lights_all_five_cells() {
        use led_core::{KeyId, LayoutVariant};

        use crate::models;

        let model = models::all()
            .iter()
            .find(|m| m.slug == "60he-plus")
            .unwrap();
        let layout = models::load_layout(&models::layout_id(model, LayoutVariant::Ansi)).unwrap();
        let frame: Vec<Rgb> = layout
            .keys
            .iter()
            .map(|k| {
                if k.id == KeyId::Space {
                    Rgb::WHITE
                } else {
                    Rgb::BLACK
                }
            })
            .collect();
        let buf = build(&layout, &frame, 6, 14);
        let lit: Vec<(usize, usize)> = (0..ROWS * COLS)
            .filter(|i| buf[i * 3..i * 3 + 3] != [0, 0, 0])
            .map(|i| (i / COLS, i % COLS))
            .collect();
        assert_eq!(lit, (4..=8).map(|c| (5, c)).collect::<Vec<_>>());
    }

    #[test]
    fn cells_outside_the_device_matrix_are_skipped() {
        let layout = Layout::generic_grid(6, 21);
        let frame = vec![Rgb::WHITE; layout.keys.len()];
        let buf = build(&layout, &frame, 6, 14);
        assert_eq!(buf.iter().filter(|b| **b != 0).count(), 6 * 14 * 3);
        // Column 14 of row 0 is beyond a 14-column board.
        assert_eq!(buf[14 * 3..14 * 3 + 3], [0, 0, 0]);
        // A matrix claimed larger than the SDK's own is clamped, not indexed out of bounds.
        let big = Layout::generic_grid(8, 30);
        let frame = vec![Rgb::WHITE; big.keys.len()];
        assert_eq!(
            build(&big, &frame, 8, 30)
                .iter()
                .filter(|b| **b != 0)
                .count(),
            BUF_LEN
        );
    }
}
