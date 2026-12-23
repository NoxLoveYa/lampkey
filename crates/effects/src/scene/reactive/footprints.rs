//! Reactive: something you cannot see walks after your fingers. The keys you press glow, and its steps, left
//! and right, come up one after the other between them in the order you typed. It paces around a held key and
//! walks off the board when nothing more comes.

use std::collections::VecDeque;

use led_core::{KeyState, Rgb, dial::footprints};

use super::{
    super::space::{distance, events, mix, positions},
    super::touches::make_room,
    glow::{Glow, seconds},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Key units between two steps, and between the left and the right foot: one row.
const STRIDE: f32 = 1.15;
const GAIT: f32 = 1.0;
/// Seconds between two steps; it runs, up to `RUN` times as fast, when keys are waiting.
const PACE: f32 = 0.095;
const RUN: f32 = 4.0;
/// Seconds between two steps around a held key, and steps per turn around it.
const PACING: f32 = 0.17;
const TURN_STEPS: f32 = 8.0;
/// Seconds a step glows, and a pressed key.
const STEP_LIFE: f32 = 1.3;
const KEY_LIFE: f32 = 2.4;
/// Seconds it waits for the next key before it leaves.
const WAIT: f32 = 1.4;
const MAX_WAITING: usize = 6;
const MAX_PRINTS: usize = 48;

/// One key that glows.
struct Print {
    pos: [f32; 2],
    age: f32,
    /// A key you pressed, not a step.
    key: bool,
    left: bool,
}

struct Walker {
    pos: [f32; 2],
    left: bool,
    /// Seconds until the next step.
    due: f32,
    /// Seconds without anywhere to go.
    idle: f32,
    /// Steps taken around a held key.
    around: f32,
}

pub(crate) struct Footprints {
    colors: Vec<Rgb>,
    speed: f32,
    stride: f32,
    pace: f32,
    /// Seconds a step glows, and a pressed key.
    step_life: f32,
    key_life: f32,
    walker: Option<Walker>,
    /// Keys it has yet to reach, next first.
    waiting: VecDeque<[f32; 2]>,
    prints: Vec<Print>,
    /// The keys that are down, newest last.
    held: Vec<[f32; 2]>,
}

impl Footprints {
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
            stride: STRIDE * dials.part(&footprints::STRIDE),
            pace: PACE / dials.part(&footprints::PACE),
            step_life: STEP_LIFE * dials.part(&footprints::PRINTS),
            key_life: KEY_LIFE * dials.part(&footprints::GLOW),
            walker: None,
            waiting: VecDeque::with_capacity(MAX_WAITING),
            prints: Vec::with_capacity(MAX_PRINTS),
            held: Vec::new(),
        }
    }

    /// Lights the key nearest to `pos`; nothing off the board.
    fn print(&mut self, ctx: &FrameCtx, pos: [f32; 2], key: bool, left: bool) {
        let near = positions(ctx).min_by(|a, b| distance(*a, pos).total_cmp(&distance(*b, pos)));
        let Some(near) = near.filter(|&n| key || distance(n, pos) < 1.0) else {
            return;
        };
        // A step on a key that glows already leaves it alone.
        if !key
            && self
                .prints
                .iter()
                .any(|p| p.pos == near && p.age < self.step_life * 0.4)
        {
            return;
        }
        self.prints.retain(|p| p.pos != near);
        let held = &self.held;
        make_room(&mut self.prints, MAX_PRINTS, |p| held.contains(&p.pos));
        self.prints.push(Print {
            pos: near,
            age: 0.0,
            key,
            left,
        });
    }

    fn press(&mut self, ctx: &FrameCtx, pos: [f32; 2]) {
        self.held.retain(|&held| held != pos);
        self.held.push(pos);
        self.print(ctx, pos, true, false);
        if self.waiting.len() >= MAX_WAITING {
            self.waiting.pop_front();
        }
        self.waiting.push_back(pos);
        // It comes in from the nearer side.
        self.walker.get_or_insert(Walker {
            pos: if pos[0] < ctx.size[0] / 2.0 {
                [-0.6, pos[1]]
            } else {
                [ctx.size[0] + 0.6, pos[1]]
            },
            left: false,
            due: 0.0,
            idle: 0.0,
            around: 0.0,
        });
    }

    /// One step: toward the next waiting key, around the held one, or off the board. `None` when there is
    /// nothing to do yet or it has left.
    fn step(&mut self, ctx: &FrameCtx) -> Option<([f32; 2], bool)> {
        let walker = self.walker.as_mut()?;
        let off = |x: f32| !(-0.7..=ctx.size[0] + 0.7).contains(&x);
        if let Some(&goal) = self.waiting.front() {
            walker.due = self.pace / (1.0 + self.waiting.len() as f32 * 0.7).min(RUN);
            (walker.idle, walker.around) = (0.0, 0.0);
            let d = distance(walker.pos, goal);
            if d <= self.stride {
                walker.pos = goal;
                self.waiting.pop_front();
                return None;
            }
            let from = walker.pos;
            walker.pos = mix(from, goal, self.stride / d);
            walker.left = !walker.left;
            // The right foot is one row below on the way across, one column aside on the way up or down.
            let [dx, dy] = [(goal[0] - from[0]).abs() / d, (goal[1] - from[1]).abs() / d];
            let out = if walker.left { 0.0 } else { GAIT };
            let down = if walker.pos[1] + GAIT > ctx.size[1] {
                -1.0
            } else {
                1.0
            };
            return Some((
                [walker.pos[0] + dy * out, walker.pos[1] + dx * out * down],
                walker.left,
            ));
        }
        if let Some(&key) = self.held.last() {
            walker.due = PACING;
            walker.idle = 0.0;
            walker.around = (walker.around + 1.0) % TURN_STEPS;
            walker.left = !walker.left;
            let turn = walker.around / TURN_STEPS * std::f32::consts::TAU;
            return Some((
                [key[0] + turn.cos() * 1.5, key[1] + turn.sin() * 1.15],
                walker.left,
            ));
        }
        walker.due = self.pace * 1.5;
        walker.idle += walker.due;
        if walker.idle < WAIT {
            return None;
        }
        let side = if walker.pos[0] < ctx.size[0] / 2.0 {
            -1.0
        } else {
            1.0
        };
        walker.pos[0] += side * self.stride;
        walker.left = !walker.left;
        let row = if walker.left { 0.0 } else { GAIT };
        let down = if walker.pos[1] + GAIT > ctx.size[1] {
            -1.0
        } else {
            1.0
        };
        let foot = ([walker.pos[0], walker.pos[1] + row * down], walker.left);
        if off(walker.pos[0]) {
            self.walker = None;
        }
        Some(foot)
    }
}

impl Effect for Footprints {
    /// A fresh print shows the first colour and turns to the last as it fades. `Next`: `At` while something
    /// glows or walks, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let dt = seconds(ctx, self.speed);
        for print in &mut self.prints {
            // A held key does not fade.
            if !self.held.contains(&print.pos) {
                print.age += dt;
            }
        }
        self.prints
            .retain(|p| p.age < if p.key { self.key_life } else { self.step_life });
        if let Some(walker) = &mut self.walker {
            // After a long frame it takes one step, not a hundred.
            walker.due = (walker.due - dt).max(-self.pace);
        }
        if self.walker.as_ref().is_some_and(|w| w.due <= 0.0)
            && let Some((pos, left)) = self.step(ctx)
        {
            self.print(ctx, pos, false, left);
        }
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => self.press(ctx, pos),
                KeyState::Up => self.held.retain(|&held| held != pos),
            }
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut glow = Glow::default();
            for print in self.prints.iter().filter(|p| distance(p.pos, pos) < 0.1) {
                if print.key {
                    let left = 1.0 - print.age / self.key_life;
                    glow.add(left.powf(0.8), 0.0);
                } else {
                    let left = 1.0 - print.age / self.step_life;
                    let hue = if print.left { 0.5 } else { 1.0 };
                    glow.add(left * left * 0.9, hue);
                }
            }
            glow.put_cooling(&self.colors, 0.75, px);
        }
        if self.prints.is_empty() && self.walker.is_none() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
