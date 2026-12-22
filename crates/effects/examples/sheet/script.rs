//! What a reactive scene is played: one press, one held key, a fast burst across the board, the space bar.

use std::time::Duration;

use led_core::{KeyId, Layout};

/// The sheet's moments in seconds, three per gesture (one row each).
pub const MOMENTS: [f64; 12] = [
    0.27, 0.45, 0.8, // one press at 0.2
    2.7, 3.6, 4.25, // held 2.5 to 4.0
    6.25, 6.6, 7.15, // burst from 6.0
    9.1, 9.35, 9.8, // space at 9.0
];
/// Seconds the script takes, the last light included.
pub const LENGTH: f64 = 11.0;

pub struct Event {
    pub at: Duration,
    /// Index into the layout's keys.
    pub key: usize,
    pub down: bool,
}

/// In time order.
pub fn events(layout: &Layout) -> Vec<Event> {
    let [w, h] = layout.size;
    // The key nearest to a spot given as fractions of the board, the space bar aside.
    let near = |x: f32, y: f32| {
        let distance = |i: usize| {
            let [kx, ky, kw, kh] = layout.keys[i].rect;
            (kx + kw / 2.0 - x * w).hypot(ky + kh / 2.0 - y * h)
        };
        (0..layout.keys.len())
            .filter(|&i| layout.keys[i].id.base() != KeyId::Space)
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
    };
    let mut events = Vec::new();
    let mut tap = |key: Option<usize>, at: f64, held: f64| {
        if let Some(key) = key {
            for (at, down) in [(at, true), (at + held, false)] {
                events.push(Event {
                    at: Duration::from_secs_f64(at),
                    key,
                    down,
                });
            }
        }
    };
    tap(near(0.3, 0.45), 0.2, 0.1);
    tap(near(0.62, 0.5), 2.5, 1.5);
    let rows = [0.3, 0.5, 0.7, 0.5];
    for i in 0..10 {
        let x = 0.08 + 0.093 * i as f32;
        tap(near(x, rows[i % 4]), 6.0 + 0.06 * i as f64, 0.05);
    }
    let space = layout.keys.iter().position(|k| k.id.base() == KeyId::Space);
    tap(space, 9.0, 0.15);
    events.sort_by_key(|e| e.at);
    events
}
