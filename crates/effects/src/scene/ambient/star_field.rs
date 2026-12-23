//! Flying through space: stars leave a dark middle as faint points, speed up and streak off the edges.

use std::f32::consts::TAU;

use led_core::Rgb;

use super::super::{
    lights::{Light, cycle, pick},
    noise::hash,
    space::{positions, time},
    tone::smoothstep,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds between two stars on one way at speed 1.0. Each second takes a star e times as far out.
const LIFE: f64 = 3.2;
/// Where a star ends: 1.0 is the edge of the board.
const END: f32 = 2.2;
/// Now and then the flight surges: seconds between two surges, how long one takes, how far it carries.
const WAIT: f64 = 8.0;
const SURGE: f32 = 1.8;
const CARRY: f32 = 1.7;
/// A streak is the way the star came in this many seconds, so a fast flight draws lines and a slow one points.
const BLUR: f32 = 0.7;

pub(crate) struct StarField {
    colors: Vec<Rgb>,
    speed: f32,
    /// This frame's.
    stars: Vec<Star>,
}

impl StarField {
    pub(crate) fn new(Params { colors, speed, .. }: Params) -> Self {
        Self {
            colors,
            speed,
            stars: Vec::new(),
        }
    }
}

/// How far the flight is at `t`, and how fast it goes: 1.0 between the surges.
fn flight(t: f64) -> (f64, f32) {
    let (n, wait) = cycle(t / WAIT);
    let p = ((wait * WAIT as f32 - 2.0) / SURGE).clamp(0.0, 1.0);
    let carried = n as f64 + f64::from(smoothstep(0.0, 1.0, p));
    let pace = 1.0 + CARRY / SURGE * 6.0 * p * (1.0 - p);
    (t + f64::from(CARRY) * carried, pace)
}

/// One star: the straight way it flies, from the middle, and the lit piece of it.
struct Star {
    /// The unit step along the longer axis, so a key's row (or column) decides alone if the way crosses it.
    way: [f32; 2],
    /// Key units along that axis.
    head: f32,
    length: f32,
    level: f32,
    color: Rgb,
}

impl Star {
    /// How bright the star is at `p`, from the middle. The way is one key wide: two rows share it only where it changes over.
    fn at(&self, [x, y]: [f32; 2]) -> f32 {
        let [wx, wy] = self.way;
        let (along, off) = if wx.abs() >= wy.abs() {
            (x * wx.signum(), y - wy * x.abs())
        } else {
            (y * wy.signum(), x - wx * y.abs())
        };
        let behind = self.head - along;
        if along < 0.0 || !(-0.5..self.length).contains(&behind) || off.abs() > 0.62 {
            return 0.0;
        }
        let front = smoothstep(-0.5, 0.3, behind);
        // The head is a whole key at full light, so it does not flicker on its way from key to key.
        let tail = 1.0 - (behind - 0.5).max(0.0) / (self.length - 0.5);
        // The middle stays dark, however many ways start there.
        let hole = smoothstep(0.6, 1.9, along);
        self.level * front * tail * hole * smoothstep(0.62, 0.45, off.abs())
    }
}

impl Effect for StarField {
    /// Every star owns a slice of the sky, so the ways spread over the board and only meet near the middle.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let (flown, pace) = flight(time(ctx, self.speed));
        // A fast flight has fewer, longer stars: no key may light up more than 3 times a second.
        let life = LIFE * f64::from(self.speed / 1.5).max(1.0);
        let (mx, my) = (ctx.size[0] / 2.0, ctx.size[1] / 2.0);
        let blur = (BLUR * pace * self.speed).min(1.3);
        let pairs = (ctx.size[0] * 0.35).clamp(3.0, 6.0) as i64;
        let count = pairs * 2;
        self.stars.clear();
        self.stars.extend((0..count).map(|i| {
            // Two stars of one colour leave almost together to opposite sides: any frame shows where the middle is.
            let start = (i % pairs) as f64 * 0.618_034 + (i / pairs) as f64 * 0.06;
            let (n, age) = cycle(flown / life + start);
            let turn = (i as f32 + 0.15 + 0.7 * hash(i, n, 0)) / count as f32 * TAU;
            // The board is wide: lean the ways towards its sides.
            let turn = turn - 0.38 * (2.0 * turn).sin();
            let to = [mx * turn.cos(), my * turn.sin()];
            let reach = to[0].abs().max(to[1].abs()).max(1e-3);
            let far = END * ((age - 1.0) * life as f32).exp();
            Star {
                way: [to[0] / reach, to[1] / reach],
                head: far * reach,
                length: (far * reach * (1.0 - (-blur).exp())).max(1.2),
                level: smoothstep(0.1, 0.25, far) * (0.2 + 0.85 * smoothstep(0.25, 0.7, far)),
                color: pick(&self.colors, hash(i % pairs, n, 2)),
            }
        }));
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for star in &self.stars {
                light.brighten(star.at([x - mx, y - my]), || star.color);
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::Layout;

    use super::*;
    use crate::KeyGrid;

    #[test]
    fn a_surge_speeds_the_flight_up_and_never_jumps() {
        let mut last = flight(0.0).0;
        let mut top = 0.0_f32;
        for i in 1..3200 {
            let (flown, pace) = flight(f64::from(i) * 0.01);
            assert!((0.009..0.04).contains(&(flown - last)), "step {i}");
            assert!(pace >= 1.0);
            (last, top) = (flown, top.max(pace));
        }
        assert!(top > 2.0);
        assert_eq!(flight(1.0), (1.0, 1.0));
    }

    /// The shared flash test runs on a small board; a large one has more stars.
    #[test]
    fn a_large_board_does_not_flash_at_top_speed() {
        let grid = KeyGrid::from_layout(&Layout::generic_grid(6, 21));
        let mut scene = StarField::new(Params::new(
            vec![Rgb::WHITE],
            4.0,
            led_core::Direction::Right,
        ));
        let mut out = vec![Rgba::CLEAR; grid.len()];
        let mut bright = vec![false; grid.len()];
        let mut rises = vec![Vec::new(); grid.len()];
        for frame in 0..3600_u32 {
            let t = Duration::from_secs(1) * frame / 60;
            scene.render(&grid.ctx(t, Duration::ZERO, &[]), &mut out);
            for (key, px) in out.iter().enumerate() {
                if !bright[key] && px.a > 102 {
                    bright[key] = true;
                    rises[key].push(frame);
                    let recent = rises[key].iter().filter(|&&f| frame - f < 60).count();
                    assert!(recent <= 3, "key {key} flashes at frame {frame}");
                } else if px.a < 38 {
                    bright[key] = false;
                }
            }
        }
    }

    #[test]
    fn a_star_is_brightest_at_its_head_and_one_row_wide() {
        let star = Star {
            way: [-1.0, 0.2],
            head: 5.0,
            length: 3.0,
            level: 1.0,
            color: Rgb::WHITE,
        };
        assert_eq!(star.at([-4.7, 1.0]), star.at([-4.7, 0.94]));
        assert!(star.at([-4.7, 1.0]) > 0.8);
        assert!(star.at([-3.5, 0.7]) < star.at([-4.5, 0.9]));
        // The next row, ahead of it, behind it, the other side.
        for dark in [[-4.7, 0.0], [-5.6, 1.1], [-1.9, 0.4], [4.7, 1.0]] {
            assert_eq!(star.at(dark), 0.0, "{dark:?}");
        }
    }
}
