//! Reactive: a meteor falls across the board onto the key you press and leaves a molten crater. Held, more come
//! down around it.

use led_core::{Direction, Rgb, dial::meteor_strike};

use super::super::{
    canvas::Canvas,
    noise::noise,
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0: the fall, the time the trail and the crater glow, and between strikes while held.
const FALL: f32 = 0.2;
const TRAIL: f32 = 0.14;
const CRATER: f32 = 1.4;
const AGAIN: f32 = 0.36;
/// More than this many presses at once drop the oldest.
const MAX_STRIKES: usize = 12;

/// A meteor, from the settings and the direction.
#[derive(Clone, Copy)]
struct Meteor {
    /// The unit vector of the fall.
    fall: [f32; 2],
    /// Key units it crosses.
    path: f32,
    trail: f32,
    /// Size of the crater, of the usual, and the seconds it glows.
    wide: f32,
    crater: f32,
}

pub(crate) struct MeteorStrike {
    colors: Vec<Rgb>,
    speed: f32,
    meteor: Meteor,
    strikes: Touches,
    canvas: Canvas,
}

impl MeteorStrike {
    /// `direction` is where the meteors fly. A board is low, so sideways they come in flat.
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            meteor: Meteor {
                fall: match direction {
                    Direction::Right => [0.89, 0.45],
                    Direction::Left => [-0.89, 0.45],
                    Direction::Up => [0.45, -0.89],
                    Direction::Down => [0.45, 0.89],
                },
                path: dials.get(&meteor_strike::PATH),
                trail: TRAIL * dials.part(&meteor_strike::TRAIL),
                wide: dials.part(&meteor_strike::CRATER),
                crater: CRATER * dials.part(&meteor_strike::STAY),
            },
            strikes: Touches::new(MAX_STRIKES),
            canvas: Canvas::new(),
        }
    }
}

/// One meteor that set out `age` seconds ago for `target`.
fn strike(
    canvas: &mut Canvas,
    colors: &[Rgb],
    meteor: Meteor,
    target: [f32; 2],
    (age, power, seed): (f32, f32, f32),
) {
    let hue = |p: f32| gradient::open(colors, p);
    let ([fx, fy], path) = (meteor.fall, meteor.path);
    canvas.paint(|[x, y]| {
        let (dx, dy) = (x - target[0], y - target[1]);
        // How far before the target, and how far off the line.
        let before = -(dx * fx + dy * fy);
        // Off along the row or the column, whichever the path crosses: one key wide, without gaps.
        let off = (dx * fy - dy * fx).abs() / fx.abs().max(fy.abs());
        if !(0.0..path).contains(&before) || off >= 0.68 {
            return None;
        }
        // Lit when the meteor passes, then it dies down: the head and the trail in one.
        let passed = age - FALL * (1.0 - before / path);
        let level = (-passed / meteor.trail).exp() * smoothstep(0.68, 0.42, off);
        (passed >= 0.0).then(|| (level * power.sqrt(), hue(passed / 0.22)))
    });
    let hit = age - FALL;
    if hit < 0.0 {
        return;
    }
    let flash = (-hit / 0.12).exp();
    canvas.dot(target, 1.3 + 0.7 * power * flash, flash * power, hue(0.4));
    canvas.dot(target, 1.0, flash, hue(0.0));
    // The crater: a torn rim thrown up round the key, cooling.
    let heat = (1.0 - hit / meteor.crater / (0.3 + 0.7 * power)).max(0.0);
    let rim = 1.5 * meteor.wide * power * (1.0 - (-hit / 0.06).exp());
    let seed = f64::from(seed) * 90.0;
    canvas.paint(|[x, y]| {
        let r = (x - target[0]).hypot(y - target[1]);
        if r > 1.5 * meteor.wide + 1.1 {
            return None;
        }
        let torn = noise(f64::from(x) * 0.9 + seed, f64::from(y) * 0.9, 0.0);
        let level = smoothstep(0.9, 0.0, (r - rim).abs()) * (0.2 + 0.8 * torn) * heat;
        Some((level * power, hue(0.45 + hit / 0.7)))
    });
    canvas.dot(target, 0.98, 0.85 * heat * power, hue(1.0 - 0.8 * heat));
}

impl Effect for MeteorStrike {
    /// White hot is the first colour; trails and craters cool to the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.strikes.take(ctx);
        let life = FALL + self.meteor.crater;
        self.strikes
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < life));
        self.canvas.begin(ctx);
        for press in self.strikes.iter() {
            let n = press.times(ctx.t, self.speed);
            // The key lights up at once: the glare before the hit.
            let glare = if n.age < FALL {
                0.7 + 0.3 * n.age / FALL
            } else {
                n.gone.map_or(0.85, |g| 0.85 * (1.0 - g / 0.3).max(0.0))
            };
            self.canvas
                .dot(press.pos, 1.0, glare, gradient::open(&self.colors, 0.15));
            let last = (n.held / AGAIN) as i64;
            let first = ((n.age - FALL - self.meteor.crater) / AGAIN)
                .ceil()
                .max(0.0) as i64;
            for k in first..=last {
                // Round the key in even steps of the golden angle, never twice in a row at one place.
                let turn = press.random(1) * 6.3 + 2.4 * k as f32;
                let far = 2.4 + 2.4 * (press.random(2) + 0.618 * k as f32).fract();
                let target = [
                    (press.pos[0] + far * 1.4 * turn.cos()).clamp(0.0, ctx.size[0]),
                    (press.pos[1] + far * 0.6 * turn.sin()).clamp(0.0, ctx.size[1]),
                ];
                let (target, power) = if k == 0 {
                    (press.pos, 0.15 + 0.85 * press.room * press.room)
                } else {
                    (target, 0.6)
                };
                let one = (n.age - k as f32 * AGAIN, power, press.random(3 + k));
                strike(&mut self.canvas, &self.colors, self.meteor, target, one);
            }
        }
        self.canvas.show(out);
        self.strikes.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
