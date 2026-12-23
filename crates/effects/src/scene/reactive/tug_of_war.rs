//! Reactive: a border down the middle, one colour on each side. Keys on the left half push it right, keys on the right
//! half push it left. At an edge that side wins: it floods the board, and the next key starts a new round.

use led_core::{KeyId, KeyState, Rgb, dial::tug_of_war as set};

use super::{
    super::{
        paint::{Nearest, blend, over, vivid},
        space::{distance, events, positions},
        stepper::Stepper,
        tone::{dim, smoothstep},
        touches::Touches,
    },
    glow::seconds,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds at speed 1.0 the sides take to spread over a whole board from the border at the first press, and real
/// seconds at least.
const SPREAD: f32 = 0.6;
const SOFT: f32 = 0.4;
/// The spring that pulls the border to its place, per second: there within 0.15 s and a little too far.
const PULL: f32 = 24.0;
const DAMP: f32 = 0.42;
const STEP: f32 = 0.004;
/// Seconds from the border's return to dark, and the part of them it takes to fade.
const REST: f32 = 2.0;
const FADE: f32 = 1.0;
/// Seconds the winner glows, and real seconds at least.
const WIN: f32 = 0.6;
const WIN_SOFT: f32 = 0.8;
/// The light of a side next to the border, and its share left at the edge of the board.
const SIDE: f32 = 0.68;
const EDGE: f32 = 0.2;
/// How pale the border is when the list has no colour for it.
const PALE: f32 = 0.7;
/// Seconds a pressed key glows on.
const KEY: f32 = 0.35;
/// More than this many presses at once drop the oldest.
const MAX_KEYS: usize = 24;

/// Where the border is, in key units from the middle.
struct Border {
    /// Half the board.
    half: f32,
    /// Where the last press put it.
    put: f32,
    /// Seconds since a key was down.
    idle: f32,
    at: f32,
    pace: f32,
    /// The left side won, and for how many seconds it has been glowing.
    won: Option<(bool, f32)>,
}

impl Border {
    fn new(half: f32) -> Self {
        Self {
            half,
            put: 0.0,
            idle: 0.0,
            at: 0.0,
            pace: 0.0,
            won: None,
        }
    }

    /// Where it wants to be: with nobody typing it goes back to the middle over `drift` seconds.
    fn goal(&self, drift: f32) -> f32 {
        self.put * (1.0 - smoothstep(0.0, drift, self.idle))
    }

    /// A press moves the border by `push` (negative is left), and may win.
    fn push(&mut self, push: f32, drift: f32) {
        if self.won.is_some() {
            return;
        }
        self.put = self.goal(drift) + push;
        self.idle = 0.0;
        if self.put.abs() >= self.half - 0.5 {
            self.won = Some((self.put > 0.0, 0.0));
        }
    }

    fn spring(&mut self, drift: f32) {
        let pull = PULL * PULL * (self.goal(drift) - self.at) - 2.0 * DAMP * PULL * self.pace;
        self.pace += pull * STEP;
        self.at += self.pace * STEP;
    }
}

pub(crate) struct TugOfWar {
    colors: Vec<Rgb>,
    speed: f32,
    push: f32,
    /// Seconds of scene time.
    drift: f32,
    /// 0 to 1: the line alone, a glow beside it, two full halves.
    glow: f32,
    jagged: f32,
    keys: Touches,
    stepper: Stepper,
    /// The round being played, and how far the sides have spread, `0.0..=1.0`.
    round: Option<(Border, f32)>,
}

impl TugOfWar {
    pub(crate) fn new(p: Params) -> Self {
        Self {
            push: p.dials.get(&set::PUSH),
            drift: p.dials.get(&set::DRIFT) * p.speed,
            glow: p.dials.part(&set::GLOW),
            jagged: p.dials.part(&set::JAGGED),
            colors: p.colors,
            speed: p.speed,
            keys: Touches::new(MAX_KEYS),
            stepper: Stepper::new(STEP, 64),
            round: None,
        }
    }

    /// Time goes by for the round, and may end it.
    fn run(&mut self, ctx: &FrameCtx) {
        let Some((border, spread)) = &mut self.round else {
            return;
        };
        let dt = seconds(ctx, self.speed);
        *spread = (*spread + dt / SPREAD.max(SOFT * self.speed)).min(1.0);
        if let Some((_, age)) = &mut border.won {
            *age += dt;
        } else if (self.keys.iter()).all(|k| k.times(ctx.t, self.speed).gone.is_some()) {
            border.idle += dt;
        }
        for _ in 0..self.stepper.steps(ctx.dt, self.speed) {
            border.spring(self.drift);
        }
        let glows = WIN.max(WIN_SOFT * self.speed);
        if border.idle >= self.drift + REST || border.won.is_some_and(|(_, age)| age >= glows) {
            self.round = None;
        }
    }
}

impl Effect for TugOfWar {
    /// The first colour is the left side, the last the right one, and with three or more a middle one is the border.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let half = ctx.size[0] / 2.0;
        self.run(ctx);
        for (ev, [x, _]) in events(ctx).filter(|(ev, _)| ev.state == KeyState::Down) {
            let (border, _) = self.round.get_or_insert_with(|| {
                self.stepper.reset();
                (Border::new(half), 0.0)
            });
            // The space bar is under both hands: it helps the side that is behind.
            let push = if ev.key.base() == KeyId::Space {
                -border.goal(self.drift).clamp(-self.push, self.push)
            } else if x < half {
                self.push
            } else {
                -self.push
            };
            border.push(push, self.drift);
        }
        self.keys.take(ctx);
        self.keys
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < KEY));

        let n = self.colors.len();
        let (left, right) = (self.colors[0], self.colors[n - 1]);
        let ahead = self.round.as_ref().map_or(0.0, |(border, _)| border.at);
        let line = if n > 2 {
            self.colors[n / 2]
        } else {
            // Of the side that is ahead.
            let pale = |c| blend(vivid(c), Rgb::WHITE, PALE);
            blend(pale(right), pale(left), 0.5 + ahead / 2.0)
        };
        if let Some((border, spread)) = &self.round {
            let middle = half + border.at;
            let across = |y: f32| {
                let side = if (y as usize).is_multiple_of(2) {
                    0.5
                } else {
                    -0.5
                };
                middle + side * self.jagged
            };
            let near = Nearest::to(ctx, across);
            let away = (border.idle - self.drift - REST + FADE) / FADE;
            let there = 1.0 - away.clamp(0.0, 1.0);
            let flood = border.won.map(|(left_won, age)| {
                let t = age / WIN.max(WIN_SOFT * self.speed);
                let color = if left_won { left } else { right };
                (color, smoothstep(0.0, 0.45, t), smoothstep(1.0, 0.65, t))
            });
            let beside = SIDE * (2.0 * self.glow).min(1.0);
            let far = EDGE + (1.0 - EDGE) * (2.0 * self.glow - 1.0).max(0.0);
            for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                let d = x - across(y);
                // From 1 at the border to 0 at the edge of the board.
                let room = if d < 0.0 { middle } else { 2.0 * half - middle };
                let close = (1.0 - d.abs() / room.max(1.0)).clamp(0.0, 1.0).powf(1.7);
                let light = beside * (far + (1.0 - far) * close);
                let shown = (spread * (2.0 * half + 2.0) - d.abs()).clamp(0.0, 1.0) * there;
                over(px, dim(if d < 0.0 { left } else { right }, light), shown);
                over(px, line, near.line(y, d.abs()) * there);
                if let Some((color, rises, stays)) = flood {
                    over(px, dim(color, 0.92), rises);
                    px.a = (f32::from(px.a) * stays).round() as u8;
                }
            }
        }
        for key in self.keys.iter() {
            let glow = 1.0 - key.times(ctx.t, self.speed).gone.unwrap_or(0.0) / KEY;
            let color = match key.key {
                KeyId::Space => line,
                _ if key.pos[0] < half => vivid(left),
                _ => vivid(right),
            };
            for (px, pos) in out.iter_mut().zip(positions(ctx)) {
                let level = smoothstep(0.95, 0.35, distance(pos, key.pos)) * glow;
                if level > 0.0 {
                    over(px, color, level);
                }
            }
        }
        if self.round.is_some() {
            next_frame(ctx.t)
        } else {
            self.keys.next(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_goes_where_it_is_pushed_and_a_little_too_far() {
        let mut b = Border::new(7.5);
        b.push(1.0, 3.0);
        let (mut most, mut there) = (0.0f32, None);
        for step in 0..250 {
            b.spring(3.0);
            most = most.max(b.at);
            if b.at >= 1.0 {
                there.get_or_insert(step as f32 * STEP);
            }
        }
        assert!(there.unwrap() < 0.15);
        assert!((1.1..1.4).contains(&most), "{most}");
        assert!((b.at - 1.0).abs() < 0.02);
    }

    #[test]
    fn it_drifts_back_and_the_edge_wins() {
        let mut b = Border::new(7.5);
        b.push(-2.0, 3.0);
        b.idle = 1.5;
        assert_eq!(b.goal(3.0), -1.0);
        // The next press goes on from where it is.
        b.push(-1.0, 3.0);
        assert_eq!((b.put, b.won), (-2.0, None));
        b.push(-5.0, 3.0);
        assert_eq!(b.won, Some((false, 0.0)));
        b.push(9.0, 3.0);
        assert_eq!(b.put, -7.0, "the round is over");
    }
}
