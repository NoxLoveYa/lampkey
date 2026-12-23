//! Reactive: the board is a metal plate and each press a touch of a flame. Heat adds up where you type, runs
//! into the keys around and cools slowly.

use std::time::Duration;

use led_core::{KeyState, Rgb, dial::typing_heat};

use super::super::{
    field::Field,
    space::{events, positions},
    stepper::Stepper,
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Spacing of the plate's cells in key units.
const CELL: f32 = 0.5;
/// Seconds per simulation step, and the most steps one frame takes.
const STEP: f32 = 1.0 / 30.0;
const MAX_STEPS: u32 = 8;
/// The heat of a press; heat per second under a held key, and the hottest a cell gets.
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
    /// A press: its radius in key units, and its heat of the usual.
    size: f32,
    touch: f32,
    spread: f32,
    /// How long it stays warm, of the usual.
    stay: f32,
    heat: Field,
    /// The plate one step later, to swap in.
    after: Field,
    steps: Stepper,
    /// Keys that are down.
    held: Vec<[f32; 2]>,
    warm: bool,
}

impl TypingHeat {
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
            size: dials.get(&typing_heat::SIZE),
            touch: dials.part(&typing_heat::HEAT),
            spread: SPREAD * dials.part(&typing_heat::SPREAD),
            stay: dials.part(&typing_heat::STAY),
            heat: Field::new(CELL),
            after: Field::new(CELL),
            steps: Stepper::new(STEP, MAX_STEPS),
            held: Vec::with_capacity(MAX_HELD),
            warm: false,
        }
    }

    fn step(&mut self) {
        for &pos in &self.held {
            self.heat.bump(pos, self.size * 0.8, BURN * STEP);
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
                let lost = (here * COOL + here * here * here * RADIATE + DRAIN) / self.stay;
                let next = here + self.spread * (around - 4.0 * here) - lost * STEP;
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
        for (ev, pos) in events(ctx) {
            self.held.retain(|&held| held != pos);
            if ev.state == KeyState::Down {
                // Hot metal takes less.
                let cold = 1.0 - 0.6 * (self.heat.sample(pos) / HOTTEST);
                self.heat.bump(pos, self.size, TOUCH * self.touch * cold);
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
            // Little heat must still light the key that is pressed.
            BRIGHT_PLAIN - (1.0 - self.touch).max(0.0)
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
