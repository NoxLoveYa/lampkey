//! A clear night: a few stars in loose groups that turn slowly together, and now and then one falls.

use std::{f64::consts::TAU, time::Duration};

use led_core::{Rgb, dial::night_sky};

use super::super::{
    lights::{Light, cycle, glow, pick, to_segment},
    noise::{hash, noise},
    space::{distance, positions, time},
    tone::smoothstep,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys of width per group of stars, and per star.
const GROUP: f32 = 7.0;
const STAR: f32 = 2.5;
/// Seconds a group takes to turn once at speed 1.0, and how far its stars stand from its middle: in key units
/// across, as a part of the board down.
const TURN: f64 = 55.0;
const WIDE: f32 = 2.4;
const HIGH: f32 = 0.4;
/// Seconds between two shooting stars, and seconds one takes, at speed 1.0. Its length in key units.
const WAIT: f32 = 7.0;
const FALL: f32 = 1.0;
const TAIL: f32 = 3.2;
/// Twinkling is slow: 30 frames a second are enough.
const FRAME: Duration = Duration::from_millis(33);

pub(crate) struct NightSky {
    colors: Vec<Rgb>,
    speed: f32,
    /// Of the usual.
    many: f32,
    size: f32,
    falling: f32,
    /// How much of its light a star loses when it twinkles.
    twinkle: f32,
    /// This frame's: where, how bright, and which colour.
    stars: Vec<([f32; 2], f32, Rgb)>,
}

impl NightSky {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            many: dials.part(&night_sky::STARS),
            size: dials.part(&night_sky::SIZE),
            falling: dials.part(&night_sky::FALLING),
            twinkle: dials.part(&night_sky::TWINKLE),
            stars: Vec::new(),
        }
    }

    /// The shooting star at `t`, if one falls: its tail's end, its head, and how bright.
    fn shooting(&self, t: f64, [w, h]: [f32; 2]) -> Option<([f32; 2], [f32; 2], f32)> {
        if self.falling == 0.0 {
            return None;
        }
        let wait = WAIT / self.falling;
        let (n, age) = cycle(t / f64::from(wait));
        // Somewhere in its turn, so the falls are not regular.
        let p = (age * wait - (wait - FALL) * hash(n, 0, 9)) / FALL;
        if !(0.0..1.0).contains(&p) {
            return None;
        }
        let side = if hash(n, 1, 9) < 0.5 { -1.0 } else { 1.0 };
        let start = 0.5 - side * (0.45 - 0.15 * hash(n, 2, 9));
        let (dx, dy) = (side * w * 0.75, h * 0.75);
        let head = [
            w * start + dx * p,
            h * (0.02 + 0.2 * hash(n, 3, 9)) + dy * p,
        ];
        let back = TAIL / dx.hypot(dy).max(1e-3);
        let tail = [head[0] - dx * back, head[1] - dy * back];
        Some((tail, head, 1.0 - p.powi(4)))
    }
}

/// How bright a star is `d` key units from its middle: a point, and a faint halo on the keys around it.
fn star(d: f32) -> f32 {
    (1.4 * glow(d, 1.25)).max(0.3 * glow(d, 2.1))
}

impl Effect for NightSky {
    /// The stars of a group stand on a slow, flat circle, each at its own distance from the middle.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let groups = (w / GROUP).round().clamp(1.0, 5.0) as i64;
        let count = ((w / STAR).clamp(2.0, 9.0) * self.many).round().max(1.0) as i64;
        let turned = (t / TURN).fract() * TAU;
        // A fast sky turns and falls faster, but it does not flicker.
        let calm = t / f64::from((self.speed / 2.0).max(1.0));
        self.stars.clear();
        self.stars.extend((0..count).map(|i| {
            let (group, place) = (i % groups, i / groups);
            let of = (count - group + groups - 1) / groups;
            let around = (place as f32 + 0.35 * hash(i, 1, 0)) / of as f32 + hash(group, 2, 0);
            let (sin, cos) = ((f64::from(around) * TAU + turned) as f32).sin_cos();
            // The first of each group is its brightest.
            let first = place == 0;
            let out = if first {
                0.8
            } else {
                0.6 + 0.4 * hash(i, 3, 0)
            };
            let size = if first {
                1.0
            } else {
                0.6 + 0.3 * hash(i, 6, 0)
            };
            let x = (group as f32 + 0.5) / groups as f32 * w + 0.8 * (hash(group, 4, 0) - 0.5);
            let y = h * (0.5 + 0.2 * (hash(group, 5, 0) - 0.5));
            let dip = smoothstep(0.5, 0.85, noise(i as f64 * 7.7, 3.0, calm * 1.1));
            (
                [x + cos * out * WIDE, y + sin * out * h * HIGH],
                size * (1.0 - self.twinkle * dip),
                *self
                    .colors
                    .iter()
                    .cycle()
                    .nth(i as usize)
                    .unwrap_or(&Rgb::BLACK),
            )
        }));
        let shooting = self.shooting(t, ctx.size);
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for &(at, level, color) in &self.stars {
                light.brighten(level * star(distance(pos, at) / self.size), || color);
            }
            if let Some((tail, head, level)) = shooting {
                let (d, along) = to_segment(pos, tail, head);
                let line = (1.3 * glow(d, 1.0)).min(1.0) * (0.12 + 0.88 * along * along);
                light.brighten(level * line, || pick(&self.colors, 0.0));
            }
            *px = light.pixel();
        }
        if shooting.is_some() {
            next_frame(ctx.t)
        } else {
            Next::At(ctx.t + FRAME)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{grid, params, render, secs};

    fn sky(id: &str, value: f32) -> NightSky {
        let mut params = params(vec![Rgb::WHITE], 1.0);
        params.dials.set(night_sky::ALL, id, value);
        NightSky::new(params)
    }

    #[test]
    fn six_stars_in_two_groups_leave_the_middle_dark() {
        let mut sky = sky("falling", 0.0);
        for t in [0.0, 13.0, 40.0] {
            let (out, _) = render(&mut sky, &grid(5, 15), secs(t), &[]);
            assert_eq!(sky.stars.len(), 6);
            let left = sky.stars.iter().filter(|s| s.0[0] < 7.5).count();
            assert_eq!(left, 3);
            // A star, and its halo on a neighbour.
            assert!(out.iter().any(|px| px.a > 100));
            assert!(out.iter().any(|px| (20..80).contains(&px.a)));
            assert!(out.iter().filter(|px| px.a < 10).count() > 20);
        }
    }

    #[test]
    fn stars_fall_as_often_as_the_setting_says() {
        let falls = |value: f32| {
            let sky = sky("falling", value);
            let shown: Vec<bool> = (0..7000)
                .map(|i| sky.shooting(f64::from(i) * 0.01, [15.0, 5.0]).is_some())
                .collect();
            shown.windows(2).filter(|w| !w[0] && w[1]).count()
        };
        assert_eq!(falls(0.0), 0);
        assert!((9..=11).contains(&falls(100.0)));
        assert!((34..=41).contains(&falls(400.0)));
    }
}
