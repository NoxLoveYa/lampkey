//! Frame (layout key order) to the SDK's color buffer.

use led_core::{Layout, color::Rgb};

/// The SDK's fixed matrix: `array_set_full` always reads 6 rows x 21 columns, whatever the model.
pub const ROWS: usize = 6;
pub const COLS: usize = 21;
pub const BUF_LEN: usize = ROWS * COLS * 3;

pub type Buffer = [u8; BUF_LEN];

/// Puts each key's color in its cell (row-major, 3 bytes per cell). Cells no key uses stay black. A space bar
/// of slots `Space.n` is that many keys, so it writes a cell for each. Cells outside the device's `max_rows x max_cols` matrix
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
        let (row, col) = (usize::from(key.matrix.0), usize::from(key.matrix.1));
        if row < rows && col < cols {
            let at = (row * COLS + col) * 3;
            buf[at..at + 3].copy_from_slice(&[color.r, color.g, color.b]);
        }
    }
    buf
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use effects::{Compositor, KeyGrid};
    use led_core::{EffectKind, EffectSpec, Layer};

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

    // A wave crosses the space bar: on 60 / 80 % boards each light under it is its own slot, so the SDK buffer
    // holds as many different colours there (`docs/SPACE-LEDS.md`). Layout file -> effects -> buffer, no hardware.

    fn buffer_cell(buf: &[u8], row: usize, col: usize) -> Rgb {
        let at = (row * COLS + col) * 3;
        Rgb::new(buf[at], buf[at + 1], buf[at + 2])
    }

    /// Hue in degrees of a saturated colour.
    fn hue(c: Rgb) -> f32 {
        let (r, g, b) = (f32::from(c.r), f32::from(c.g), f32::from(c.b));
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        let h = if max == r {
            (g - b) / d % 6.0
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0).rem_euclid(360.0)
    }

    /// Renders the default wave of `layout_id` at `t` and returns the buffer cells `(5, 4)..(5, 8)`.
    fn bar_cells(layout_id: &str, rows: u8, cols: u8, t: Duration) -> Vec<Rgb> {
        let layout = crate::models::load_layout(layout_id).unwrap();
        let grid = KeyGrid::from_layout(&layout);
        let wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        let (frame, _) = Compositor::new(&[wave]).render(&grid.ctx(t, Duration::ZERO, &[]));
        let buf = build(&layout, &frame, rows, cols);
        (4..=8).map(|col| buffer_cell(&buf, 5, col)).collect()
    }

    #[test]
    fn a_wave_on_the_60he_plus_puts_four_different_colours_under_the_space_bar() {
        for ms in [0, 700, 2500] {
            let mut cells = bar_cells("wooting/60he-plus-ansi", 6, 14, Duration::from_millis(ms));
            // Cell (5, 6) is the switch's own: no light of the bar.
            assert_eq!(cells.remove(2), Rgb::BLACK);
            for (i, a) in cells.iter().enumerate() {
                for b in &cells[i + 1..] {
                    assert_ne!(a, b, "t = {ms} ms: {cells:?}");
                }
            }
            // The wave moves one way across the bar: neighbouring hues step the same direction.
            let steps: Vec<f32> = cells
                .windows(2)
                .map(|w| (hue(w[1]) - hue(w[0]) + 540.0).rem_euclid(360.0) - 180.0)
                .collect();
            assert!(
                steps.iter().all(|s| *s > 0.0) || steps.iter().all(|s| *s < 0.0),
                "t = {ms} ms: hue steps {steps:?} for {cells:?}"
            );
        }
    }

    #[test]
    fn every_60_and_80_percent_layout_with_a_segmented_bar_shows_a_colour_per_light() {
        for (id, rows, cols, lights) in [
            ("wooting/60he-ansi", 6, 14, 4),
            ("wooting/60he-v2-iso", 6, 14, 5),
            ("wooting/80he-ansi", 6, 17, 4),
            ("wooting/80he-jis", 6, 17, 5),
        ] {
            let cells = bar_cells(id, rows, cols, Duration::from_millis(900));
            let mut unique = cells.clone();
            unique.retain(|c| *c != Rgb::BLACK);
            unique.sort_by_key(|c| (c.r, c.g, c.b));
            unique.dedup();
            assert_eq!(unique.len(), lights, "{id}: {cells:?}");
        }
    }

    #[test]
    fn a_board_with_one_space_led_still_shows_one_colour_there() {
        // Wooting Two: one `Space` key at (5, 6); the cells beside it stay black.
        let cells = bar_cells("wooting/two-he-iso", 6, 21, Duration::from_millis(900));
        assert_ne!(cells[2], Rgb::BLACK);
        assert!(
            cells
                .iter()
                .enumerate()
                .all(|(i, c)| i == 2 || *c == Rgb::BLACK)
        );
    }
}
