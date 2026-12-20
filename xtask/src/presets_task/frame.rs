//! The thumbnail of a preset: one color per key of a layout, rendered with the real compositor.

use std::time::Duration;

use effects::{Compositor, KeyGrid, scale_brightness};
use led_core::{Frame, KeyEvent, KeyId, KeyState, Layout, Rgb, preset::Preset};

/// Render steps. Wave and breathing depend only on the time; ripples and fades keep state, so the
/// render walks up to the end time in steps instead of jumping there.
const STEP_MS: u64 = 100;
/// Reactive effects get one press of the centre key here, held to the end.
const PRESS_MS: u64 = 500;
const END_MS: u64 = 1100;

/// The frame at 1.1 s, in layout key order, with the preset's brightness applied.
pub fn render(preset: &Preset, layout: &Layout) -> Vec<Rgb> {
    let grid = KeyGrid::from_layout(layout);
    let mut compositor = Compositor::new(&preset.layers);
    let press = [KeyEvent {
        key: centre_key(layout),
        state: KeyState::Down,
        t: ms(PRESS_MS),
    }];
    let mut frame = Frame::for_layout(layout, Rgb::BLACK);
    for t in (0..=END_MS).step_by(STEP_MS as usize) {
        let input: &[KeyEvent] = if t == PRESS_MS { &press } else { &[] };
        let dt = if t == 0 { Duration::ZERO } else { ms(STEP_MS) };
        frame = compositor.render(&grid.ctx(ms(t), dt, input)).0;
    }
    scale_brightness(&mut frame, preset.brightness);
    frame.into_vec()
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The key whose centre is nearest to the centre of the layout.
fn centre_key(layout: &Layout) -> KeyId {
    let [w, h] = layout.size;
    let dist = |k: &&led_core::KeyDef| {
        let [x, y, kw, kh] = k.rect;
        (x + kw / 2.0 - w / 2.0).powi(2) + (y + kh / 2.0 - h / 2.0).powi(2)
    };
    layout
        .keys
        .iter()
        .min_by(|a, b| dist(a).total_cmp(&dist(b)))
        .map_or(KeyId::Grid(0), |k| k.id)
}
