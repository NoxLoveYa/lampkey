//! Helpers for effect tests: render at fixed times, build key events.

use std::time::Duration;

use led_core::{Direction, KeyDef, KeyEvent, KeyId, KeyState, Layout, LayoutVariant, Rgb};

use crate::{Effect, KeyGrid, Next, Params, Rgba};

pub(crate) const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

pub(crate) fn secs(s: f32) -> Duration {
    Duration::from_secs_f32(s)
}

/// [`Params`] of an effect that has no direction.
pub(crate) fn params(colors: Vec<Rgb>, speed: f32) -> Params {
    Params::new(colors, speed, Direction::Right)
}

pub(crate) fn grid(rows: u8, cols: u8) -> KeyGrid {
    KeyGrid::from_layout(&Layout::generic_grid(rows, cols))
}

pub(crate) fn board_60() -> Layout {
    Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
    ))
    .unwrap()
}

/// How bright a key looks over a black layer, `0.0..=1.0`: its luminance, weighted, not linearized.
pub(crate) fn light(px: Rgba) -> f32 {
    let [r, g, b] = [px.rgb.r, px.rgb.g, px.rgb.b].map(f32::from);
    (0.2126 * r + 0.7152 * g + 0.0722 * b) * f32::from(px.a) / (255.0 * 255.0)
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

/// A 5 x 2 board: `KeyA` at the top left, and a space bar on the row below, either one `Space` key or 5 slots
/// `Space.1..5` (a fifth each), as on a 60 / 80 % Wooting board. Frame order: `KeyA`, then the bar.
pub(crate) fn bar_grid(segmented: bool) -> KeyGrid {
    let def = |id: KeyId, x: f32, w: f32, col: u8| KeyDef {
        id,
        label: id.to_string(),
        rect: [x, 1.0, w, 1.0],
        matrix: (1, col),
    };
    let mut keys = vec![KeyDef {
        id: KeyId::KeyA,
        label: "A".into(),
        rect: [0.0, 0.0, 1.0, 1.0],
        matrix: (0, 0),
    }];
    if segmented {
        keys.extend((1..=5u8).map(|n| def(KeyId::SpaceLed(n), f32::from(n - 1), 1.0, n - 1)));
    } else {
        keys.push(def(KeyId::Space, 0.0, 5.0, 2));
    }
    KeyGrid::from_layout(&Layout {
        id: "bar".into(),
        name: "Bar".into(),
        model: "Bar".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys,
        size: [5.0, 2.0],
    })
}

/// A press or release of a named key (not a grid cell).
pub(crate) fn named(key: KeyId, state: KeyState, t: Duration) -> KeyEvent {
    KeyEvent { key, state, t }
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
