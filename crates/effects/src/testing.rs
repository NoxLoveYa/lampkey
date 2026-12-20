//! Helpers for effect tests: render at fixed times, build key events.

use std::time::Duration;

use led_core::{KeyEvent, KeyId, KeyState, Layout};

use crate::{Effect, KeyGrid, Next, Rgba};

pub(crate) const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

pub(crate) fn secs(s: f32) -> Duration {
    Duration::from_secs_f32(s)
}

pub(crate) fn grid(rows: u8, cols: u8) -> KeyGrid {
    KeyGrid::from_layout(&Layout::generic_grid(rows, cols))
}

pub(crate) fn key(cell: u16) -> KeyId {
    KeyId::Grid(cell)
}

pub(crate) fn down(cell: u16, t: Duration) -> KeyEvent {
    KeyEvent {
        key: key(cell),
        state: KeyState::Down,
        t,
    }
}

pub(crate) fn up(cell: u16, t: Duration) -> KeyEvent {
    KeyEvent {
        key: key(cell),
        state: KeyState::Up,
        t,
    }
}

/// One render at `t` with `input`, over a cleared frame.
pub(crate) fn render(
    effect: &mut dyn Effect,
    grid: &KeyGrid,
    t: Duration,
    input: &[KeyEvent],
) -> (Vec<Rgba>, Next) {
    let mut out = vec![Rgba::CLEAR; grid.len()];
    let next = effect.render(&grid.ctx(t, Duration::ZERO, input), &mut out);
    (out, next)
}

/// Largest per-channel difference between two colors.
pub(crate) fn diff(a: Rgba, b: Rgba) -> u8 {
    [
        a.rgb.r.abs_diff(b.rgb.r),
        a.rgb.g.abs_diff(b.rgb.g),
        a.rgb.b.abs_diff(b.rgb.b),
        a.a.abs_diff(b.a),
    ]
    .into_iter()
    .max()
    .unwrap_or(0)
}
