//! A cloth of broad bands that go over and under each other, with a thin thread in it.

use std::{f64::consts::TAU, time::Duration};

use led_core::{Direction, Rgb, dial::weave};

use super::super::{
    laps::turn,
    space::{heading, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Keys per second that the bands slide.
const SLIDE: f32 = 0.2;
/// Keys from one thread to the next, at least: of narrow bands every third would be more thread than cloth.
const APART: f32 = 7.0;
/// The light that runs along the lying bands: keys from one to the next, and keys per second.
const SHEEN: f64 = 9.0;
const RUN: f64 = 1.0 / 3.0;
/// Keys over which one band turns into the next.
const EDGE: f32 = 0.4;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct Weave {
    /// Two at least.
    cloth: Vec<Rgb>,
    thread: Option<Rgb>,
    speed: f32,
    direction: Direction,
    /// Keys an upright band is wide, and rows a lying one is high.
    size: [f32; 2],
    /// Of the usual.
    slide: f32,
    contrast: f32,
}

impl Weave {
    pub(crate) fn new(
        Params {
            mut colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        let first = gradient::open(&colors, 0.0);
        let last = gradient::open(&colors, 1.0);
        match colors.len() {
            0 | 1 => colors = vec![first, dim(first, 0.3)],
            2 => {}
            _ => {
                colors.pop();
            }
        }
        let wide = dials.get(&weave::WIDTH);
        Self {
            cloth: colors,
            thread: (dials.get(&weave::THREAD) == 0.0).then_some(last),
            speed,
            direction,
            // Whole rows: the keys lie in rows, and half of one cannot be lit.
            size: [wide, (wide * 2.0 / 3.0).round().max(1.0)],
            slide: dials.part(&weave::SLIDE),
            contrast: dials.part(&weave::CONTRAST),
        }
    }
}

/// What the bands of one way are at a key.
struct Band {
    color: Rgb,
    /// 1 on every other band, -1 between.
    turn: f32,
    /// How much of the key is thread, `0.0..=1.0`.
    thread: f32,
}

/// The bands `size` keys wide, `at` keys along.
fn band(cloth: &[Rgb], at: f64, size: f32) -> Band {
    let i = (at / f64::from(size)).floor() as i64;
    let into = (at - i as f64 * f64::from(size)) as f32;
    let beside = if into < size - into { i - 1 } else { i + 1 };
    // Half and half on the line between two bands.
    let own = 0.5 + 0.5 * smoothstep(0.0, EDGE, into.min(size - into));
    let color = |i: i64| cloth[i.rem_euclid(cloth.len() as i64) as usize];
    let turn = if i.rem_euclid(2) == 0 { 1.0 } else { -1.0 };
    // Every third band has one. An odd number, so both kinds of band get theirs.
    let every = ((APART / size).ceil() as i64 | 1).max(3);
    // In the middle of a wide band, else on its first key: on a line between two rows it would light neither.
    let middle = if size > 2.5 { size / 2.0 } else { 0.5 };
    Band {
        color: gradient::open(&[color(beside), color(i)], own),
        turn: turn * (2.0 * own - 1.0),
        thread: if i.rem_euclid(every) == 1 {
            1.0 - smoothstep(0.35, 0.75, (into - middle).abs())
        } else {
            0.0
        },
    }
}

impl Effect for Weave {
    /// The bands across `direction` slide toward it, the others lie still. The last colour is the thread, the others
    /// the cloth.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [hx, hy] = heading(self.direction).map(f64::from);
        let gone = t * f64::from(SLIDE * self.slide);
        let run = turn(t, RUN / SHEEN);
        let [wide, high] = self.size;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let upright = band(&self.cloth, f64::from(x) - hx * gone, wide);
            let lying = band(&self.cloth, f64::from(y) - hy * gone, high);
            // 1 where the upright band lies on top, -1 where the lying one does.
            let over = upright.turn * lying.turn;
            let below = 0.5 - 0.5 * over;
            let color = gradient::open(
                &[upright.color, lying.color],
                0.5 - 0.5 * self.contrast * over,
            );
            let along = (f64::from(x) * TAU / SHEEN) as f32;
            let sheen = 1.0 - 0.09 * (1.0 + (along - run).cos());
            let mut color = dim(color, sheen * (1.0 - 0.7 * self.contrast * below));
            if let Some(thread) = self.thread {
                // The lying thread dives under the upright bands.
                color = gradient::open(&[color, thread], lying.thread * below);
                color = gradient::open(&[color, thread], upright.thread);
            }
            *px = Rgba::opaque(color);
        }
        Next::At(ctx.t + FRAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb::new(255, 0, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    #[test]
    fn bands_take_turns_and_every_third_has_a_thread() {
        let at = |at: f64| band(&[RED, BLUE], at, 3.0);
        for (i, color) in [(0, RED), (1, BLUE), (2, RED), (-1, BLUE)] {
            let b = at(f64::from(i) * 3.0 + 1.5);
            assert_eq!(b.color, color, "band {i}");
            assert_eq!(b.turn, if color == RED { 1.0 } else { -1.0 }, "band {i}");
            assert_eq!(b.thread, if i == 1 { 1.0 } else { 0.0 }, "band {i}");
        }
        // One band turns into the next without a step, also below 0 and after days.
        for line in [3.0, 6.0, 0.0, -3.0, 3.0e6] {
            let (a, b) = (at(line - 1e-4), at(line + 1e-4));
            assert!((a.turn - b.turn).abs() < 0.01, "at {line}");
            assert!(a.color.r.abs_diff(b.color.r) <= 2, "at {line}");
        }
    }
}
