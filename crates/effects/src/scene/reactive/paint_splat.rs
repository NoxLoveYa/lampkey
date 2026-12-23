//! Reactive: each press throws paint at the board: a blot, drops that fly off and land around it, a run that
//! drips down. New paint covers old; it dries and flakes off key by key.

use led_core::{KeyState, Rgb, dial::paint_splat};

use super::{
    super::lights::to_segment,
    super::touches::make_room,
    super::{
        noise::{hash, noise},
        space::{distance, events, mix, positions},
        tone::{alpha, gradient, smoothstep},
    },
    glow::{EDGE, cover, seconds},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Key units: how much the edge of the blot varies, and what a held key adds a second, at most.
const RAGGED: f32 = 0.55;
const POUR: f32 = 0.7;
const MAX_POUR: f32 = 1.3;
/// Seconds after a splat until the next one is full again: fast typing throws less paint each time.
const REFILL: f32 = 0.45;
/// Seconds the drops fly.
const FLIGHT: f32 = 0.2;
/// The run: when it starts, and how fast one of 2.2 keys goes (key units a second). A longer one goes faster, or
/// it would dry on the way.
const DRIP_AFTER: f32 = 0.35;
const DRIP_SPEED: f32 = 1.5;
/// Seconds until the first keys flake off, how much later the last ones do, and how long one takes.
const DRY: f32 = 1.6;
const DRY_SPREAD: f32 = 1.9;
const FLAKE: f32 = 0.45;
/// Paint under newer paint dries faster, by this much per newer splat.
const CROWD: f32 = 0.6;
const MAX_SPLATS: usize = 12;

/// The paint itself, from the settings.
#[derive(Clone, Copy)]
struct Mix {
    /// Radius of a blot, key units.
    blot: f32,
    drops: f32,
    /// How far a run goes, key units.
    drip: f32,
    /// `DRY` and `DRY_SPREAD`.
    dry: [f32; 2],
}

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
    /// What is the same for every key, worked out once a frame: the drops, and the run's place and length.
    drops: Vec<Drop>,
    run: [f32; 2],
}

/// A drop where it is now; its tail while it flies.
struct Drop {
    head: [f32; 2],
    tail: Option<[f32; 2]>,
    size: f32,
}

impl Splat {
    fn random(&self, n: usize) -> f32 {
        hash(self.number as i64, n as i64, 71)
    }

    /// How much of the key at `pos` this splat covers, drying left out.
    fn cover(&self, paint: Mix, pos: [f32; 2]) -> f32 {
        let [dx, dy] = [pos[0] - self.pos[0], pos[1] - self.pos[1]];
        let d = dx.hypot(dy);
        // Nothing of it gets further: the drops, or the run under a held key.
        if d > 7.0 + 2.0 * (paint.blot - 1.0).max(0.0) + (paint.drip - 2.2).max(0.0) {
            return 0.0;
        }
        let spread = 0.75 + 0.25 * (self.age / 0.08).min(1.0);
        let blot = paint.blot * (0.55 + 0.45 * self.load);
        let [x, length] = self.run;
        // The ragged edge is worked out only for a key it can reach, or one the run below it can.
        let widest = (blot + 1.3 * RAGGED * self.load) * spread + self.poured;
        let by_run = length > 0.0 && (pos[0] - x).abs() < 0.35 + EDGE;
        let mut covered = 0.0_f32;
        if d < widest + EDGE || by_run {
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
            let radius = (blot + (edge - 0.35) * 2.0 * RAGGED * self.load) * spread + self.poured;
            covered = cover(radius - d);
            if by_run {
                let end = [x, self.pos[1] + radius.max(0.4) + length];
                covered = covered.max(cover(0.35 - to_segment(pos, [x, self.pos[1]], end).0));
            }
        }
        for drop in &self.drops {
            // A drop and its tail are small: most keys are outside the box around them.
            let from = drop.tail.unwrap_or(drop.head);
            let reach = drop.size.max(0.3) + EDGE;
            let outside = |a: usize| {
                pos[a] < from[a].min(drop.head[a]) - reach
                    || pos[a] > from[a].max(drop.head[a]) + reach
            };
            if outside(0) || outside(1) {
                continue;
            }
            covered = covered.max(cover(drop.size - distance(pos, drop.head)));
            if let Some(tail) = drop.tail {
                covered = covered.max(0.6 * cover(0.3 - to_segment(pos, tail, drop.head).0));
            }
        }
        // Paint has a hard edge.
        smoothstep(0.2, 0.62, covered)
    }

    /// Moves the drops and the run to where they are now.
    fn throw(&mut self, paint: Mix) {
        // Thrown hard, stopped by the board.
        let f = 1.0 - (1.0 - (self.age / FLIGHT).min(1.0)).powi(2);
        let mut drops = std::mem::take(&mut self.drops);
        drops.clear();
        drops.extend((0..(paint.drops * self.load) as usize).map(|i| {
            let (end, size) = self.drop(paint, i);
            Drop {
                head: mix(self.pos, end, f),
                tail: (f < 1.0).then(|| mix(self.pos, end, f * 0.6)),
                size,
            }
        }));
        self.drops = drops;
        // Held, it runs further; without a run there is none to lengthen.
        let most = (paint.drip + self.poured * (paint.drip / 2.2).min(1.0)) * self.load;
        let length =
            ((self.age - DRIP_AFTER) * DRIP_SPEED * (paint.drip / 2.2).max(1.0)).clamp(0.0, most);
        self.run = [self.pos[0] + (self.random(90) - 0.5) * 1.6, length];
    }

    /// Where the drop `i` lands, and its radius.
    fn drop(&self, paint: Mix, i: usize) -> ([f32; 2], f32) {
        let turn = (i as f32 + self.random(i) * 0.8) / paint.drops;
        // A large blot must not cover them all.
        let reach = 2.0 + 2.4 * self.random(i + 20) + (paint.blot - 1.0).max(0.0);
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
    fn paint(&self, [dry, spread]: [f32; 2], pos: [f32; 2]) -> f32 {
        let far = distance(pos, self.pos);
        let spot = hash((pos[0] * 8.0) as i64, (pos[1] * 8.0) as i64, 13);
        let from = dry + spread * (0.65 * spot + 0.35 * (1.0 - far / 4.0).clamp(0.0, 1.0));
        let matt = 1.0 - 0.5 * smoothstep(0.25, dry, self.dried);
        matt * (1.0 - smoothstep(from, from + FLAKE, self.dried))
    }
}

pub(crate) struct PaintSplat {
    colors: Vec<Rgb>,
    speed: f32,
    paint: Mix,
    /// Oldest first.
    splats: Vec<Splat>,
    thrown: usize,
}

impl PaintSplat {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let stay = dials.part(&paint_splat::STAY);
        Self {
            colors,
            speed,
            paint: Mix {
                blot: dials.get(&paint_splat::SIZE),
                drops: dials.get(&paint_splat::DROPS),
                drip: dials.get(&paint_splat::DRIP),
                dry: [DRY * stay, DRY_SPREAD * stay],
            },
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
        let [dry, spread] = self.paint.dry;
        self.splats.retain(|s| s.dried < dry + spread + FLAKE);
    }
}

impl Effect for PaintSplat {
    /// Each splat has one colour of the list, in turn. `Next`: `At` while paint is left, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.advance(seconds(ctx, self.speed));
        for (ev, pos) in events(ctx) {
            for splat in self.splats.iter_mut().filter(|s| s.pos == pos) {
                splat.held = false;
            }
            if ev.state == KeyState::Down {
                make_room(&mut self.splats, MAX_SPLATS, |s| s.held);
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
                    drops: Vec::new(),
                    run: [0.0; 2],
                });
                self.thrown += 1;
            }
        }
        for splat in &mut self.splats {
            splat.throw(self.paint);
        }
        let colors = self.colors.len().max(1);
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let (mut level, mut top) = (0.0, 0);
            for splat in &self.splats {
                // Flaked off first: it is the cheaper one to find out.
                let paint = splat.paint(self.paint.dry, pos);
                if paint <= 0.0 {
                    continue;
                }
                let covered = splat.cover(self.paint, pos);
                if covered <= 0.0 {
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
