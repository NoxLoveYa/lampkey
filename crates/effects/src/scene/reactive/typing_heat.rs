//! Reactive: the board is a metal plate and each press a touch of a flame. Heat adds up where you type, runs
//! into the keys around and cools slowly.

use std::time::Duration;

use led_core::{Direction, KeyState, Rgb};

use super::{
    super::{
        field::Field,
        space::positions,
        stepper::Stepper,
        tone::{alpha, gradient, smoothstep},
    },
    rea_a_shared::events,
};
use crate::{Effect, FrameCtx, Next, Rgba};

/// Spacing of the plate's cells in key units.
const CELL: f32 = 0.5;
/// Seconds per simulation step, and the most steps one frame takes.
const STEP: f32 = 1.0 / 30.0;
const MAX_STEPS: u32 = 8;
/// A press: its radius in key units and its heat; heat per second under a held key, and the hottest a cell gets.
const TOUCH_RADIUS: f32 = 2.1;
const TOUCH: f32 = 0.48;
const BURN: f32 = 1.5;
const HOTTEST: f32 = 1.25;
/// The share of the difference that runs to a neighbour each step.
const SPREAD: f32 = 0.05;
/// Heat lost per second: a share, a share of its cube (hot metal glows its heat away), and a fixed amount.
const COOL: f32 = 0.09;
const RADIATE: f32 = 0.5;
const DRAIN: f32 = 0.03;
/// Heat below `FAINT` is dark, above `BRIGHT` fully lit.
const FAINT: f32 = 0.07;
const BRIGHT: f32 = 0.42;
/// With a single colour only the light can show how hot it is.
const BRIGHT_PLAIN: f32 = 0.85;
/// Slow: 30 frames a second are enough.
const FRAME: Duration = Duration::from_millis(33);
const MAX_HELD: usize = 10;

pub(crate) struct TypingHeat {
    colors: Vec<Rgb>,
    speed: f32,
    heat: Field,
    /// The plate one step later, to swap in.
    after: Field,
    steps: Stepper,
    /// Keys that are down.
    held: Vec<[f32; 2]>,
    warm: bool,
}

impl TypingHeat {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            heat: Field::new(CELL),
            after: Field::new(CELL),
            steps: Stepper::new(STEP, MAX_STEPS),
            held: Vec::with_capacity(MAX_HELD),
            warm: false,
        }
    }

    fn step(&mut self) {
        for &pos in &self.held {
            self.heat.bump(pos, TOUCH_RADIUS * 0.8, BURN * STEP);
        }
        let (cols, rows) = (self.heat.cols(), self.heat.rows());
        for y in 0..rows {
            for x in 0..cols {
                let (ix, iy) = (x as isize, y as isize);
                let here = self.heat.get(ix, iy);
                let around = self.heat.get(ix - 1, iy)
                    + self.heat.get(ix + 1, iy)
                    + self.heat.get(ix, iy - 1)
                    + self.heat.get(ix, iy + 1);
                let lost = here * COOL + here * here * here * RADIATE + DRAIN;
                let next = here + SPREAD * (around - 4.0 * here) - lost * STEP;
                self.after.values_mut()[y * cols + x] = next.clamp(0.0, HOTTEST);
            }
        }
        std::mem::swap(&mut self.heat, &mut self.after);
    }
}

impl Effect for TypingHeat {
    /// Warm metal shows the first colour, the hottest the last. `Next`: `At` while the plate is warm, then
    /// `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.heat.fit(ctx.size);
        self.after.fit(ctx.size);
        if self.warm {
            for _ in 0..self.steps.steps(ctx.dt, self.speed) {
                self.step();
            }
            self.warm = !self.held.is_empty() || self.heat.values().iter().any(|&t| t > FAINT);
            if !self.warm {
                self.heat.values_mut().fill(0.0);
            }
        } else {
            self.steps.reset();
        }
        for (pos, state) in events(ctx) {
            self.held.retain(|&held| held != pos);
            if state == KeyState::Down {
                // Hot metal takes less.
                let cold = 1.0 - 0.6 * (self.heat.sample(pos) / HOTTEST);
                self.heat.bump(pos, TOUCH_RADIUS, TOUCH * cold);
                if self.held.len() < MAX_HELD {
                    self.held.push(pos);
                }
                self.warm = true;
            }
        }
        if !self.warm {
            return Next::OnInput;
        }
        let bright = if self.colors.len() > 1 {
            BRIGHT
        } else {
            BRIGHT_PLAIN
        };
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let heat = self.heat.sample(pos);
            let a = alpha(smoothstep(FAINT, bright, heat));
            if a > 0 {
                *px = Rgba::new(gradient::open(&self.colors, (heat - 0.12) / 0.8), a);
            }
        }
        Next::At(ctx.t + FRAME)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
