//! A whole day on the board: night, a sun that climbs out of a red ground, noon, dusk and the moon.

use std::{f32::consts::PI, time::Duration};

use led_core::{Rgb, dial::daybreak};

use super::super::{
    laps::mix,
    lights::cycle,
    space::{distance, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds from one sunrise to the next.
const DAY: f32 = 60.0;
/// Of a day: how long before sunrise the scene begins.
const BEFORE: f64 = 0.06;
/// The least part of a day between sunset and sunrise: the glow needs it to go from one side to the other.
const SHORTEST: f32 = 0.05;
/// Of the width: where the sun rises. It sets as far from the other side.
const EAST: f32 = 0.06;
/// Rows from the top of the board to the middle of the sun at noon.
const NOON: f32 = 1.3;
/// Keys.
const MOON: f32 = 1.0;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct Daybreak {
    night: Rgb,
    /// Near the sun first, far from it last.
    glow: Vec<Rgb>,
    sun: Rgb,
    day: Rgb,
    speed: f32,
    /// Scene seconds.
    length: f32,
    /// Of the length: the part between sunset and sunrise.
    dark: f32,
    /// Keys.
    radius: f32,
    /// How much of the moon shows, `0.0..=1.0`.
    moon: f32,
}

impl Daybreak {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let first = gradient::open(&colors, 0.0);
        let last = gradient::open(&colors, 1.0);
        let pale = gradient::open(&[last, Rgb::WHITE], 0.5);
        let (night, glow, sun, day) = match colors[..] {
            // One colour has only its light to tell the hours with.
            [] | [_] => (
                dim(first, 0.3),
                vec![dim(first, 0.7)],
                first,
                dim(first, 0.45),
            ),
            [_, _] => (first, vec![last], pale, last),
            [_, glow, _] => (first, vec![glow], pale, last),
            [_, ref glow @ .., sun, _] => (first, glow.to_vec(), sun, last),
        };
        let part = dials.part(&daybreak::NIGHT);
        Self {
            night,
            glow,
            sun,
            day,
            speed,
            length: DAY * dials.part(&daybreak::DAY),
            dark: part.max(SHORTEST),
            radius: dials.get(&daybreak::SUN) / 2.0,
            // In a very short night it would race over the board.
            moon: if dials.get(&daybreak::MOON) == 0.0 {
                smoothstep(0.0, 0.15, part)
            } else {
                0.0
            },
        }
    }

    /// The hour at `t`.
    fn hour(&self, t: f64) -> Hour {
        let lap = cycle(t / f64::from(self.length) - BEFORE).1;
        let light = 1.0 - self.dark;
        let up = lap < light;
        let along = if up {
            lap / light
        } else {
            (lap - light) / self.dark
        };
        let arc = (PI * along).sin().max(0.0);
        Hour {
            up,
            along,
            arc,
            height: if up { arc } else { -arc },
        }
    }
}

struct Hour {
    /// The sun is, else the moon.
    up: bool,
    /// How far it is on its way over the board, and how high, `0.0..=1.0`.
    along: f32,
    arc: f32,
    /// Of the sun, `-1.0..=1.0`: below 0 it is night.
    height: f32,
}

/// `c` without a part of its grey: a red glow over a blue sky is violet, not mud.
fn vivid(c: Rgb, part: f32) -> Rgb {
    let top = f32::from(c.r.max(c.g).max(c.b));
    let grey = f32::from(c.r.min(c.g).min(c.b)) * part;
    if top - grey < 1.0 {
        return c;
    }
    let channel = |v: u8| ((f32::from(v) - grey) * top / (top - grey)).round() as u8;
    Rgb::new(channel(c.r), channel(c.g), channel(c.b))
}

impl Effect for Daybreak {
    /// The first colour is the night, the last the sky at noon, the one before it the sun, and those between the glow
    /// around a low sun.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let Hour {
            up,
            along,
            arc,
            height,
        } = self.hour(time(ctx, self.speed));
        let [w, h] = ctx.size;
        let across = |along: f32| w * mix([EAST, 1.0 - EAST], along);
        let radius = if up { self.radius } else { MOON };
        let body = [
            across(along),
            h + radius - (h + radius - NOON) * arc.powf(0.8),
        ];
        let light = smoothstep(0.1, 0.75, height);
        let low = smoothstep(-0.55, 0.05, height) * (1.0 - smoothstep(0.35, 0.8, height));
        // After sunset the glow stays where the sun went, before sunrise it waits where it will come.
        let glow_x = match (up, along < 0.5) {
            (true, _) => body[0],
            (false, true) => across(1.0),
            (false, false) => across(0.0),
        };
        let disc = if up {
            let near = gradient::open(&self.glow, 0.0);
            gradient::open(&[near, self.sun], smoothstep(0.0, 0.6, height))
        } else {
            dim(gradient::open(&[self.day, Rgb::WHITE], 0.6), 0.85)
        };
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            // Rows above the ground.
            let rows = h - y - 0.5;
            let ground = 1.0 - rows / (h - 1.0).max(1.0);
            let off = distance([x, y], body);
            let halo = if up {
                1.0 - smoothstep(radius, radius + 4.0, off)
            } else {
                0.0
            };
            let night = dim(self.night, 0.55 + 0.35 * smoothstep(0.6, 1.0, ground));
            let day = dim(
                self.day,
                (0.72 + 0.1 * ground + 0.18 * halo).clamp(0.0, 1.0),
            );
            let sky = gradient::open(&[night, day], light);

            let reach = 1.0 - smoothstep(1.5, 8.0, (x - glow_x).abs());
            let band = (1.0 - smoothstep(0.4, 3.2, rows)) * (0.2 + 0.8 * reach);
            let above = 0.4 * (1.0 - smoothstep(1.0, 5.5, rows)) * reach;
            let glow = low * band.max(above);
            let red = gradient::open(&self.glow, 1.0 - reach);
            let mut color = vivid(
                gradient::open(&[sky, red], glow),
                0.8 * smoothstep(0.0, 0.25, glow) * (1.0 - glow),
            );
            let cover = 1.0 - smoothstep(radius - 0.25, radius + 0.2, off);
            if up {
                let hot = 0.45 * (1.0 - smoothstep(0.0, radius, off));
                let body = gradient::open(&[disc, Rgb::WHITE], hot);
                color = gradient::open(&[color, body], cover);
                // By day its rim glares: gold half over blue would be a dirty green.
                color = gradient::open(&[color, Rgb::WHITE], 2.0 * cover * (1.0 - cover) * light);
            } else {
                color = gradient::open(&[color, disc], cover * self.moon);
            }
            *px = Rgba::opaque(color);
        }
        Next::At(ctx.t + FRAME)
    }
}

#[cfg(test)]
mod tests {
    use led_core::Dials;

    use super::*;
    use crate::{KeyGrid, testing::board_60};

    fn day(night: f32) -> Daybreak {
        let mut dials = Dials::default();
        dials.set(daybreak::ALL, daybreak::NIGHT.id, night);
        Daybreak::new(Params {
            colors: led_core::Scene::Daybreak.default_colors(),
            speed: 1.0,
            direction: led_core::Direction::Right,
            dials,
        })
    }

    /// Over two days, joins included, no key changes faster than a sun with a clear edge must make it.
    #[test]
    fn the_day_has_no_jump_with_any_night() {
        let grid = KeyGrid::from_layout(&board_60());
        for night in [0.0, 1.0, 33.0, 60.0] {
            let mut scene = day(night);
            let mut last: Option<Vec<Rgba>> = None;
            for i in 0..4800 {
                let ctx = grid.ctx(FRAME * i, FRAME, &[]);
                let mut now = vec![Rgba::CLEAR; ctx.centers.len()];
                scene.render(&ctx, &mut now);
                let most = last.iter().flat_map(|l| l.iter().zip(&now)).map(|(a, b)| {
                    let (a, b) = (a.rgb, b.rgb);
                    (a.r.abs_diff(b.r))
                        .max(a.g.abs_diff(b.g))
                        .max(a.b.abs_diff(b.b))
                });
                let most = most.max().unwrap_or(0);
                assert!(most < 96, "night {night}: {most} at frame {i}");
                last = Some(now);
            }
        }
    }

    #[test]
    fn the_sun_is_up_for_the_rest_of_the_day() {
        for (night, share) in [(0.0, 0.95), (33.0, 0.67), (60.0, 0.4)] {
            let scene = day(night);
            let up = (0..600)
                .filter(|&i| scene.hour(f64::from(i) * 0.1).up)
                .count();
            assert!((up as f32 / 600.0 - share).abs() < 0.01, "{night}: {up}");
        }
    }
}
