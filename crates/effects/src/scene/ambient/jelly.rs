//! One big soft body that crouches, leaps, lands flat and wobbles.

use led_core::{Rgb, dial::jelly};

use super::super::{
    laps::mix,
    noise::hash,
    space::positions,
    stepper::Stepper,
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds per simulation step, and the most steps one frame takes (speed 4 at 30 fps needs 16).
const STEP: f32 = 1.0 / 120.0;
const MAX_STEPS: u32 = 24;
/// Its radius at rest, as a part of the board's height.
const SIZE: f32 = 0.34;
/// Key units per second squared.
const GRAVITY: f32 = 11.0;
/// The spring that pulls the body back into shape, and what calms it. Soft and slow: a tighter one blinks the
/// keys at its edge.
const SPRING: f32 = 110.0;
const CALM: f32 = 5.0;
/// Above this speed it leaps faster but sits and wobbles no faster, or its edge would flicker.
const FASTEST: f32 = 0.85;
/// Seconds it sits after landing, and the last part of that when it crouches for the leap.
const SIT: f32 = 1.7;
const CROUCH: f32 = 0.45;
/// Seconds in which a key follows the light once a setting is changed: away from the usual shape the edges would flash
/// more often than the WCAG limit allows.
const EASE: f32 = 0.15;
/// How tall it may get, 1 being round. The width makes up for it.
const TALL: [f32; 2] = [0.55, 1.5];

pub(crate) struct Jelly {
    colors: Vec<Rgb>,
    speed: f32,
    /// Its radius at rest, as a part of the board's height.
    round: f32,
    /// How high it leaps, of the usual.
    leap: f32,
    /// Seconds it sits after landing.
    sit: f32,
    /// What calms the spring.
    calm: f32,
    /// Whether keys follow slowly, and the cover and shade each has reached.
    eased: bool,
    seen: Vec<[f32; 2]>,
    steps: Stepper,
    size: [f32; 2],
    body: Body,
}

struct Body {
    pos: [f32; 2],
    vel: [f32; 2],
    /// Height over round height, and its change per second.
    tall: f32,
    stretch: f32,
    /// How far the top leans sideways per key unit, and its change per second.
    lean: f32,
    tip: f32,
    /// Seconds on the ground, `None` in the air.
    sat: Option<f32>,
    leaps: i64,
}

impl Jelly {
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
            round: SIZE * dials.part(&jelly::SIZE),
            leap: dials.part(&jelly::LEAP),
            sit: SIT * dials.part(&jelly::SIT),
            calm: CALM / dials.part(&jelly::WOBBLE),
            eased: !dials.is_empty(),
            seen: Vec::new(),
            steps: Stepper::new(STEP, MAX_STEPS),
            size: [0.0; 2],
            body: Body {
                pos: [0.0; 2],
                vel: [0.0; 2],
                tall: 1.0,
                stretch: 0.0,
                lean: 0.0,
                tip: 0.0,
                sat: None,
                leaps: 0,
            },
        }
    }

    fn radius(&self) -> f32 {
        (self.size[1] * self.round).min(self.size[0] * 0.4).max(0.3)
    }

    /// Drops it in from the top when the board is new or another size.
    fn fit(&mut self, size: [f32; 2]) {
        if self.size != size {
            self.size = size;
            self.body.pos = [size[0] * 0.3, 0.0];
            self.body.vel = [2.0, 0.0];
            self.body.sat = None;
        }
    }

    fn step(&mut self) {
        let [w, h] = self.size;
        let r = self.radius();
        let wobble = STEP * (FASTEST / self.speed).min(1.0);
        let body = &mut self.body;
        let mut shape = 1.0;
        match &mut body.sat {
            None => {
                body.vel[1] += GRAVITY * STEP;
                body.pos[0] += body.vel[0] * STEP;
                body.pos[1] += body.vel[1] * STEP;
                shape = 1.0 + (body.vel[1].abs() * 0.05).min(0.3);
                if body.vel[1] > 0.0 && body.pos[1] + r * body.tall >= h {
                    // The fall goes into the shape, the run into the lean.
                    body.stretch -= body.vel[1] * 1.7;
                    body.tip += body.vel[0] * 1.5;
                    body.vel = [0.0; 2];
                    body.sat = Some(0.0);
                }
            }
            Some(sat) => {
                *sat += wobble;
                if *sat > self.sit - CROUCH {
                    shape = 0.62;
                }
                if *sat > self.sit {
                    body.leaps += 1;
                    // To another part of the board: far enough to be a leap.
                    let goal = w * (0.15 + 0.7 * hash(body.leaps, 1, 0));
                    let mut way = goal - body.pos[0];
                    if way.abs() < w * 0.2 {
                        way = w * 0.33 * if body.pos[0] < w * 0.5 { 1.0 } else { -1.0 };
                    }
                    // Just under the top edge at the highest point.
                    let rise = (h - 2.2 * r).max(0.3) * (0.75 + 0.25 * hash(body.leaps, 2, 0));
                    let up = (2.0 * GRAVITY * rise * self.leap).sqrt();
                    body.vel = [way / (2.0 * up / GRAVITY), -up];
                    body.stretch += 6.0;
                    body.sat = None;
                }
            }
        }
        body.stretch += ((shape - body.tall) * SPRING - body.stretch * self.calm) * wobble;
        body.tall += body.stretch * wobble;
        if !(TALL[0]..=TALL[1]).contains(&body.tall) {
            body.tall = body.tall.clamp(TALL[0], TALL[1]);
            body.stretch *= -0.3;
        }
        let pull = if body.sat.is_none() {
            -body.vel[0] * 0.04
        } else {
            0.0
        };
        body.tip += ((pull - body.lean) * SPRING * 0.6 - body.tip * self.calm) * wobble;
        body.lean = (body.lean + body.tip * wobble).clamp(-0.5, 0.5);
        // The walls push it narrow.
        let wide = r / body.tall;
        let (left, right) = (wide.min(w * 0.5), (w - wide).max(w * 0.5));
        if body.pos[0] < left || body.pos[0] > right {
            body.pos[0] = body.pos[0].clamp(left, right);
            if body.sat.is_none() {
                body.stretch += body.vel[0].abs() * 0.8;
                body.vel[0] *= -0.7;
            }
        }
        if body.sat.is_some() {
            body.pos[1] = h - r * body.tall;
        }
    }
}

impl Effect for Jelly {
    /// Lit from the upper left: the first colour is the shine, the last the far rim.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fit(ctx.size);
        for _ in 0..self.steps.steps(ctx.dt, self.speed) {
            self.step();
        }
        let r = self.radius();
        let body = &self.body;
        // The first picture is there at once.
        let follow = if self.seen.len() == out.len() {
            1.0 - (-ctx.dt.as_secs_f32() / EASE).exp()
        } else {
            1.0
        };
        self.seen.resize(out.len(), [0.0; 2]);
        for ((px, [x, y]), seen) in out.iter_mut().zip(positions(ctx)).zip(&mut self.seen) {
            let v = (y - body.pos[1]) / (r * body.tall);
            let u = (x - body.pos[0] + v * r * body.lean) / (r / body.tall);
            // A little square: a soft body, not a ball.
            let d = (u.abs().powf(2.4) + v.abs().powf(2.4)).powf(1.0 / 2.4);
            let shine = 1.0 - smoothstep(0.1, 1.0, (u + 0.4).hypot(v + 0.45));
            let rim = smoothstep(0.5, 1.0, d);
            let cover = 1.0 - smoothstep(0.7, 1.35, d);
            let shade = (0.6 + 0.4 * shine.max(rim * 0.6)).min(1.0);
            let now = [cover, shade];
            if self.eased {
                *seen = [0, 1].map(|i| mix([seen[i], now[i]], follow));
            } else {
                *seen = now;
            }
            let a = alpha(seen[0]);
            if a > 0 {
                let at = 0.45 + 0.3 * u + 0.35 * v - 0.6 * shine;
                let color = gradient::open(&self.colors, at);
                *px = Rgba::new(dim(color, seen[1]), a);
            }
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_leaps_lands_and_stays_on_the_board() {
        for size in [[15.0, 5.0], [23.0, 6.5], [1.0, 1.0]] {
            let mut scene = Jelly::new(Params::new(
                vec![Rgb::WHITE],
                1.0,
                led_core::Direction::Right,
            ));
            scene.fit(size);
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for _ in 0..(120.0 / STEP) as usize {
                scene.step();
                let body = &scene.body;
                assert!((0.0..=size[0]).contains(&body.pos[0]));
                assert!((-1.0..=size[1]).contains(&body.pos[1]), "{}", body.pos[1]);
                (left, right) = (left.min(body.pos[0]), right.max(body.pos[0]));
            }
            assert!(scene.body.leaps > 20);
            assert!(size[0] < 2.0 || right - left > size[0] * 0.4, "all over it");
        }
    }
}
