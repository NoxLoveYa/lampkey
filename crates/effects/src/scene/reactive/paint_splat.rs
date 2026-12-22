//! Reactive: each press throws paint at the board: a blot, drops that fly off and land around it, a run that
//! drips down. New paint covers old; it dries and flakes off key by key.

use led_core::{Direction, KeyState, Rgb};

use super::{
    super::{
        noise::{hash, noise},
        space::positions,
        tone::{alpha, gradient, smoothstep},
    },
    rea_a_shared::{between, cover, distance, events, seconds, to_line},
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Radius of the blot in key units, how much its edge varies, and what a held key adds a second, at most.
const BLOT: f32 = 1.0;
const RAGGED: f32 = 0.55;
const POUR: f32 = 0.7;
const MAX_POUR: f32 = 1.3;
const DROPS: usize = 6;
/// Seconds after a splat until the next one is full again: fast typing throws less paint each time.
const REFILL: f32 = 0.45;
/// Seconds the drops fly.
const FLIGHT: f32 = 0.2;
/// The run: when it starts, how fast it goes (key units a second), and how far.
const DRIP_AFTER: f32 = 0.35;
const DRIP_SPEED: f32 = 1.5;
const DRIP: f32 = 2.2;
/// Seconds until the first keys flake off, how much later the last ones do, and how long one takes.
const DRY: f32 = 1.6;
const DRY_SPREAD: f32 = 1.9;
const FLAKE: f32 = 0.45;
/// Paint under newer paint dries faster, by this much per newer splat.
const CROWD: f32 = 0.6;
const MAX_SPLATS: usize = 12;

struct Splat {
    pos: [f32; 2],
    /// Which splat it is: its shape and its colour.
    number: usize,
    held: bool,
    /// Seconds; and the seconds it has dried, which run faster under newer paint and stop while held.
    age: f32,
    dried: f32,
    poured: f32,
    /// How much paint was thrown, up to 1.
    load: f32,
}

impl Splat {
    fn random(&self, n: usize) -> f32 {
        hash(self.number as i64, n as i64, 71)
    }

    /// How much of the key at `pos` this splat covers, drying left out.
    fn cover(&self, pos: [f32; 2]) -> f32 {
        let [dx, dy] = [pos[0] - self.pos[0], pos[1] - self.pos[1]];
        let d = dx.hypot(dy);
        if d > 7.0 {
            return 0.0;
        }
        // A ragged edge: noise around the circle, another one for each splat.
        let (sin, cos) = if d > 0.0 {
            (dy / d, dx / d)
        } else {
            (0.0, 1.0)
        };
        let edge = noise(
            f64::from(cos) * 1.4 + 9.0,
            f64::from(sin) * 1.4 + 9.0,
            self.number as f64 + 0.5,
        );
        let spread = 0.75 + 0.25 * (self.age / 0.08).min(1.0);
        let blot = BLOT * (0.55 + 0.45 * self.load);
        let radius = (blot + (edge - 0.35) * 2.0 * RAGGED * self.load) * spread + self.poured;
        let mut covered = cover(radius - d);
        for i in 0..(DROPS as f32 * self.load) as usize {
            let (end, size) = self.drop(i);
            // Thrown hard, stopped by the board.
            let f = 1.0 - (1.0 - (self.age / FLIGHT).min(1.0)).powi(2);
            let head = between(self.pos, end, f);
            covered = covered.max(cover(size - distance(pos, head)));
            if f < 1.0 {
                // Its tail while it flies.
                let tail = between(self.pos, end, f * 0.6);
                covered = covered.max(0.6 * cover(0.3 - to_line(pos, tail, head).0));
            }
        }
        let most = (DRIP + self.poured) * self.load;
        let length = ((self.age - DRIP_AFTER) * DRIP_SPEED).clamp(0.0, most);
        let x = self.pos[0] + (self.random(90) - 0.5) * 1.6;
        let run = to_line(
            pos,
            [x, self.pos[1]],
            [x, self.pos[1] + radius.max(0.4) + length],
        );
        if length > 0.0 {
            covered = covered.max(cover(0.35 - run.0));
        }
        // Paint has a hard edge.
        smoothstep(0.2, 0.62, covered)
    }

    /// Where the drop `i` lands, and its radius.
    fn drop(&self, i: usize) -> ([f32; 2], f32) {
        let turn = (i as f32 + self.random(i) * 0.8) / DROPS as f32;
        let reach = 2.0 + 2.4 * self.random(i + 20);
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        (
            // Wider than high, like the board.
            [
                self.pos[0] + cos * reach * 1.15,
                self.pos[1] + sin * reach * 0.8,
            ],
            0.2 + 0.4 * self.random(i + 40),
        )
    }

    /// Light of its paint at `pos`: wet paint shines, dry paint is matt and flakes off, the edge first.
    fn paint(&self, pos: [f32; 2]) -> f32 {
        let far = distance(pos, self.pos);
        let spot = hash((pos[0] * 8.0) as i64, (pos[1] * 8.0) as i64, 13);
        let from = DRY + DRY_SPREAD * (0.65 * spot + 0.35 * (1.0 - far / 4.0).clamp(0.0, 1.0));
        let matt = 1.0 - 0.5 * smoothstep(0.25, DRY, self.dried);
        matt * (1.0 - smoothstep(from, from + FLAKE, self.dried))
    }
}

pub(crate) struct PaintSplat {
    colors: Vec<Rgb>,
    speed: f32,
    /// Oldest first.
    splats: Vec<Splat>,
    thrown: usize,
}

impl PaintSplat {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            splats: Vec::with_capacity(MAX_SPLATS),
            thrown: 0,
        }
    }

    fn advance(&mut self, dt: f32) {
        let last = self.splats.len().saturating_sub(1);
        for (i, splat) in self.splats.iter_mut().enumerate() {
            splat.age += dt;
            if splat.held {
                splat.poured = (splat.poured + POUR * dt).min(MAX_POUR);
            } else {
                splat.dried += dt * (1.0 + CROWD * (last - i) as f32);
            }
        }
        self.splats.retain(|s| s.dried < DRY + DRY_SPREAD + FLAKE);
    }
}

impl Effect for PaintSplat {
    /// Each splat has one colour of the list, in turn. `Next`: `At` while paint is left, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.advance(seconds(ctx, self.speed));
        for (pos, state) in events(ctx) {
            for splat in self.splats.iter_mut().filter(|s| s.pos == pos) {
                splat.held = false;
            }
            if state == KeyState::Down {
                if self.splats.len() >= MAX_SPLATS {
                    self.splats.remove(0);
                }
                let load = self
                    .splats
                    .last()
                    .map_or(1.0, |s| 0.2 + 0.8 * (s.age / REFILL).min(1.0));
                self.splats.push(Splat {
                    pos,
                    number: self.thrown,
                    held: true,
                    age: 0.0,
                    dried: 0.0,
                    poured: 0.0,
                    load,
                });
                self.thrown += 1;
            }
        }
        let colors = self.colors.len().max(1);
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let (mut level, mut top) = (0.0, 0);
            for splat in &self.splats {
                let covered = splat.cover(pos);
                let paint = splat.paint(pos);
                if covered <= 0.0 || paint <= 0.0 {
                    continue;
                }
                // Over the older paint, and the colour is the upper one's: paint does not glow through.
                level = level * (1.0 - covered) + paint * covered;
                if covered > 0.35 || level <= paint * covered {
                    top = splat.number;
                }
            }
            let a = alpha(level);
            if a > 0 {
                let color = gradient::looped(&self.colors, (top % colors) as f32 / colors as f32);
                *px = Rgba::new(color, a);
            }
        }
        if self.splats.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
