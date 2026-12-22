//! Reactive: a held key blows a bubble that grows; let go, it floats up, swaying, and pops into drops at the
//! top. A tap makes a small one.

use led_core::{Direction, KeyState, Rgb};

use super::{
    super::{
        noise::hash,
        space::positions,
        tone::{gradient, smoothstep},
    },
    rea_a_shared::{distance, events, seconds},
};
use crate::{
    Effect, FrameCtx, Next, Rgba,
    builtin::{alpha, next_frame},
};

/// Radius of a new bubble, and the largest, in key units; how fast it closes in on that, per second.
const SMALL: f32 = 0.55;
const LARGE: f32 = 2.3;
const BLOW: f32 = 1.0;
/// Key units a second: when let go, and gained each second.
const RISE: f32 = 1.0;
const LIFT: f32 = 2.6;
/// The sway to the sides: key units, and turns a second.
const SWAY: f32 = 0.45;
const SWAY_RATE: f32 = 0.9;
/// Seconds a bubble floats at least, for one blown in the top row.
const FLOAT_MIN: f32 = 0.4;
/// Seconds the drops of a popped bubble fly, and how far.
const POP: f32 = 0.38;
const SPRAY: f32 = 1.5;
const DROPS: f32 = 6.0;
const MAX_BUBBLES: usize = 20;

struct Bubble {
    /// The key it comes from.
    key: [f32; 2],
    height: f32,
    radius: f32,
    seed: f32,
    age: f32,
    /// Seconds since the release; `None` while held.
    free: Option<f32>,
    /// Seconds since it popped.
    popped: Option<f32>,
}

impl Bubble {
    fn advance(&mut self, dt: f32) {
        self.age += dt;
        if let Some(popped) = &mut self.popped {
            *popped += dt;
        } else if let Some(free) = &mut self.free {
            *free += dt;
            let speed = RISE + LIFT * *free;
            self.height = self.key[1] - (RISE + speed) / 2.0 * *free;
            // At the top: a large one shows half of itself still.
            if *free >= FLOAT_MIN && self.height < 0.35 {
                self.popped = Some(0.0);
            }
        } else {
            self.radius += (LARGE - self.radius) * (1.0 - (-BLOW * dt).exp());
        }
    }

    fn center(&self) -> [f32; 2] {
        let free = self.free.unwrap_or(0.0);
        let sway = SWAY * (free * 3.0).min(1.0);
        let turn = (free * SWAY_RATE + self.seed).fract() * std::f32::consts::TAU;
        [
            self.key[0] + sway * (turn.sin() - (self.seed * std::f32::consts::TAU).sin()),
            self.height,
        ]
    }

    /// Light at `pos`, and the place in the colour list: the skin shimmers around the ring.
    fn light(&self, pos: [f32; 2]) -> (f32, f32) {
        let center = self.center();
        let d = distance(pos, center);
        if d > self.radius + SPRAY + 1.0 {
            return (0.0, 0.0);
        }
        let turn = (pos[1] - center[1]).atan2(pos[0] - center[0]) / std::f32::consts::TAU;
        let hue = turn + self.seed + self.age * 0.12;
        if let Some(popped) = self.popped {
            let f = popped / POP;
            let ring = self.radius + SPRAY * f;
            // Drops, evenly around the ring.
            let slot = ((turn + self.seed) * DROPS).rem_euclid(1.0) - 0.5;
            let aside = slot / DROPS * std::f32::consts::TAU * ring;
            let drop = 1.0 - (d - ring).hypot(aside) / 0.75;
            return (drop.max(0.0) * (1.0 - f) * 1.4, hue);
        }
        let skin = 1.0 - ((d - self.radius) / 0.62).powi(2);
        // The light that a window leaves at the upper left.
        let glint = 1.0
            - (turn + 0.375)
                .rem_euclid(1.0)
                .min(1.0 - (turn + 0.375).rem_euclid(1.0))
                * 5.0;
        let mut level = skin.max(0.0) * (0.68 + 0.32 * glint.max(0.0));
        if self.radius < 1.0 {
            // Too small for a hole: a bead.
            level = smoothstep(0.95, 0.35, d / (self.radius + 0.35));
        }
        // The key that blows glows.
        if self.free.is_none() && distance(pos, self.key) < 0.3 {
            level = level.max(0.75);
        }
        (level, hue)
    }
}

pub(crate) struct BubbleBlower {
    colors: Vec<Rgb>,
    speed: f32,
    bubbles: Vec<Bubble>,
    blown: i64,
}

impl BubbleBlower {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            bubbles: Vec::with_capacity(MAX_BUBBLES),
            blown: 0,
        }
    }
}

impl Effect for BubbleBlower {
    /// Where two bubbles overlap, the brighter skin shows. `Next`: `At` while one is there, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let dt = seconds(ctx, self.speed);
        for bubble in &mut self.bubbles {
            bubble.advance(dt);
        }
        self.bubbles.retain(|b| b.popped.is_none_or(|p| p < POP));
        for (pos, state) in events(ctx) {
            for bubble in self.bubbles.iter_mut().filter(|b| b.key == pos) {
                bubble.free.get_or_insert(0.0);
            }
            if state == KeyState::Down {
                if self.bubbles.len() >= MAX_BUBBLES {
                    self.bubbles.remove(0);
                }
                self.bubbles.push(Bubble {
                    key: pos,
                    height: pos[1],
                    radius: SMALL,
                    seed: hash(self.blown, 5, 9),
                    age: 0.0,
                    free: None,
                    popped: None,
                });
                self.blown += 1;
            }
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let (level, hue) = self
                .bubbles
                .iter()
                .map(|b| b.light(pos))
                .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a });
            let a = alpha(level.min(1.0));
            if a > 0 {
                *px = Rgba::new(gradient::looped(&self.colors, hue), a);
            }
        }
        if self.bubbles.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
