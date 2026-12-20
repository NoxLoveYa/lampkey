//! A wave crosses the space bar: on 60 / 80 % boards each LED under it is its own slot, so the SDK buffer
//! holds 5 different colours there (`docs/SPACE-LEDS.md`). Layout file -> effects -> buffer, no hardware.

use std::time::Duration;

use effects::{Compositor, KeyGrid};
use led_core::{EffectKind, EffectSpec, Layer, Rgb};
use provider_wooting::{
    buffer::{COLS, build},
    models,
};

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

/// Renders the default wave of `layout_id` at `t` and returns the 5 buffer cells `(5, 4)..(5, 8)`.
fn bar_cells(layout_id: &str, rows: u8, cols: u8, t: Duration) -> Vec<Rgb> {
    let layout = models::load_layout(layout_id).unwrap();
    let grid = KeyGrid::from_layout(&layout);
    let wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
    let (frame, _) = Compositor::new(&[wave]).render(&grid.ctx(t, Duration::ZERO, &[]));
    let buf = build(&layout, &frame, rows, cols);
    (4..=8).map(|col| buffer_cell(&buf, 5, col)).collect()
}

#[test]
fn a_wave_on_the_60he_plus_puts_five_different_colours_under_the_space_bar() {
    for ms in [0, 700, 2500] {
        let cells = bar_cells("wooting/60he-plus-ansi", 6, 14, Duration::from_millis(ms));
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
fn every_60_and_80_percent_layout_with_a_segmented_bar_shows_five_colours() {
    for (id, rows, cols) in [
        ("wooting/60he-ansi", 6, 14),
        ("wooting/60he-v2-iso", 6, 14),
        ("wooting/80he-ansi", 6, 17),
        ("wooting/80he-jis", 6, 17),
    ] {
        let cells = bar_cells(id, rows, cols, Duration::from_millis(900));
        let mut unique = cells.clone();
        unique.sort_by_key(|c| (c.r, c.g, c.b));
        unique.dedup();
        assert_eq!(unique.len(), 5, "{id}: {cells:?}");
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
