//! Flying through space: stars leave the middle and speed up toward the edges.

use led_core::{Direction, Rgb};

use super::super::{
    amb_a_shared::{Light, cycle, glow, pick, to_segment},
    noise::hash,
    space::{positions, time},
    tone::smoothstep,
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Seconds a star takes from the middle to past the edge at speed 1.0.
const LIFE: f64 = 4.2;
/// The flight surges: how far the clock runs ahead and back, in seconds, and how fast that swings.
const SURGE: f64 = 0.45;
const SURGE_RATE: f64 = 0.45;
/// How much closer a star starts than it ends, as a power of e.
const DEPTH: f32 = 2.6;

pub(crate) struct StarField {
    colors: Vec<Rgb>,
    speed: f32,
}

impl StarField {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

/// The point `p` (`0.0..1.0`) of the way around the board's edge, from its middle.
fn edge([w, h]: [f32; 2], p: f32) -> [f32; 2] {
    let along = p * 2.0 * (w + h);
    if along < w {
        [along - w / 2.0, -h / 2.0]
    } else if along < w + h {
        [w / 2.0, along - w - h / 2.0]
    } else if along < 2.0 * w + h {
        [1.5 * w + h - along, h / 2.0]
    } else {
        [-w / 2.0, 2.0 * w + 1.5 * h - along]
    }
}

impl Effect for StarField {
    /// Every star owns a piece of the board's edge to fly to, so none crosses a key right after another.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let flown = t + SURGE * (t * SURGE_RATE).sin();
        let pace = (1.0 + SURGE * SURGE_RATE * (t * SURGE_RATE).cos()) as f32;
        let (mx, my) = (ctx.size[0] / 2.0, ctx.size[1] / 2.0);
        let count = (ctx.size[0] * 0.8).clamp(6.0, 20.0) as i64;
        let stars: Vec<_> = (0..count)
            .map(|i| {
                // The golden ratio spreads the starts, so neighbours never fly side by side.
                let (n, age) = cycle(flown / LIFE + i as f64 * 0.618_034);
                let to = edge(ctx.size, (i as f32 + 0.8 * hash(i, n, 0)) / count as f32);
                // 1.0 is the edge of the board.
                let far = 1.45 * (DEPTH * (age - 1.0)).exp();
                let near = far * (-0.42 * pace).exp();
                let at = |r: f32| [mx + to[0] * r, my + to[1] * r];
                let level = smoothstep(0.1, 0.55, far) * (0.9 + 0.3 * hash(i, n, 1));
                (at(near), at(far), level, pick(&self.colors, hash(i, n, 2)))
            })
            .collect();
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for &(tail, head, level, color) in &stars {
                let (d, along) = to_segment(pos, tail, head);
                light.brighten(level * glow(d, 1.2) * (0.04 + 0.96 * along * along), || {
                    color
                });
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_runs_once_around_the_board() {
        let at = |p| edge([6.0, 2.0], p);
        assert_eq!(at(0.0), [-3.0, -1.0]);
        assert_eq!(at(7.0 / 16.0), [3.0, 0.0]);
        assert_eq!(at(0.5), [3.0, 1.0]);
        assert_eq!(at(15.0 / 16.0), [-3.0, 0.0]);
        assert_eq!(at(1.0), at(0.0));
    }
}
