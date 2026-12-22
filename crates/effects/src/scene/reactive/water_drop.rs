//! Reactive: each press is a drop into a small pool. A height field carries the rings, so they cross,
//! add up and come back from the edges.

use std::time::Duration;

use led_core::{Direction, KeyId, KeyState, Rgb};

use super::super::{
    field::Field,
    space::{events, positions},
    stepper::Stepper,
    tone::{alpha, gradient, smoothstep},
    touches::make_room,
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Spacing of the height field in key units.
const CELL: f32 = 0.5;
/// Seconds per simulation step, and the most steps one frame takes (speed 4 at 30 fps needs 8).
const STEP: f32 = 1.0 / 60.0;
const MAX_STEPS: u32 = 12;
/// Wave speed squared, in cells per step: 0.06 is about 7 keys a second.
const WAVE: f32 = 0.06;
/// Kept each step of the motion and of the height: how fast the pool calms.
const DAMP: f32 = 0.986;
const LEAK: f32 = 0.998;
/// The drop: its radius in key units and its height. A release lifts a smaller one.
const DROP_RADIUS: f32 = 1.6;
const DROP: f32 = 1.0;
const LIFT: f32 = -0.4;
/// Heights below `FAINT` are dark, above `FULL` fully lit. A trough is this much as bright as a crest.
const FAINT: f32 = 0.028;
const FULL: f32 = 0.19;
const TROUGH: f32 = 0.35;
/// Seconds the pressed key itself glows at speed 1.0.
const SPLASH: f32 = 0.22;
/// More than this many splashes at once drop the oldest.
const MAX_SPLASHES: usize = 16;

pub(crate) struct WaterDrop {
    colors: Vec<Rgb>,
    speed: f32,
    /// Heights now, and one step ago: the difference is the motion.
    now: Field,
    before: Field,
    steps: Stepper,
    /// The keys still splashing, and since when; oldest first.
    splashes: Vec<([f32; 2], Duration)>,
    /// The keys that went down on this board: only their release lifts the water. A scene made new while a key
    /// is down stays dark when it comes up.
    down: Vec<KeyId>,
    /// False once the pool is flat: nothing is simulated then.
    moving: bool,
}

impl WaterDrop {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            now: Field::new(CELL),
            before: Field::new(CELL),
            steps: Stepper::new(STEP, MAX_STEPS),
            splashes: Vec::with_capacity(MAX_SPLASHES),
            down: Vec::new(),
            moving: false,
        }
    }

    /// One step of the wave equation. The edges reflect: a point outside reads as the edge itself.
    fn step(&mut self) {
        let (cols, rows) = (self.now.cols(), self.now.rows());
        for y in 0..rows {
            for x in 0..cols {
                let (ix, iy) = (x as isize, y as isize);
                let here = self.now.get(ix, iy);
                let around = self.now.get(ix - 1, iy)
                    + self.now.get(ix + 1, iy)
                    + self.now.get(ix, iy - 1)
                    + self.now.get(ix, iy + 1);
                // `before` is read at this point only, so the next height can go straight into it.
                let last = &mut self.before.values_mut()[y * cols + x];
                *last = (here + (here - *last) * DAMP + WAVE * (around - 4.0 * here)) * LEAK;
            }
        }
        std::mem::swap(&mut self.now, &mut self.before);
    }

    /// True while some height or motion is still large enough to see.
    fn stirred(&self) -> bool {
        self.now
            .values()
            .iter()
            .zip(self.before.values())
            .any(|(now, before)| now.abs() > FAINT || (now - before).abs() > FAINT * 0.15)
    }
}

impl Effect for WaterDrop {
    /// Crests glow in the first colour, troughs dimmer and toward the last. `Next`: `At` while the pool
    /// moves, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.now.fit(ctx.size);
        self.before.fit(ctx.size);
        // Before the new drops: after a rest `dt` is long, and they must not be a frame old already.
        if self.moving {
            for _ in 0..self.steps.steps(ctx.dt, self.speed) {
                self.step();
            }
        } else {
            self.steps.reset();
        }
        for (ev, pos) in events(ctx) {
            let key = ev.key.base();
            let height = match ev.state {
                KeyState::Down => {
                    if !self.down.contains(&key) {
                        self.down.push(key);
                    }
                    make_room(&mut self.splashes, MAX_SPLASHES, |_| false);
                    self.splashes.push((pos, ev.t));
                    DROP
                }
                KeyState::Up => {
                    let Some(i) = self.down.iter().position(|&k| k == key) else {
                        continue;
                    };
                    self.down.swap_remove(i);
                    LIFT
                }
            };
            // Into both: the drop starts at rest and splits into a ring.
            self.now.bump(pos, DROP_RADIUS, height);
            self.before.bump(pos, DROP_RADIUS, height);
            self.moving = true;
        }
        let splash = SPLASH / self.speed;
        self.splashes
            .retain(|&(_, at)| ctx.t.saturating_sub(at).as_secs_f32() < splash);
        if self.moving && !self.stirred() {
            self.now.values_mut().fill(0.0);
            self.before.values_mut().fill(0.0);
            self.moving = false;
        }

        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let height = self.now.sample(pos);
            // A trough is a third as bright as a crest: rings read as bright and dim bands.
            let strength = height.max(-height * TROUGH);
            let mut level = smoothstep(FAINT, FULL, strength);
            // Where in the colour list, over the heights that light a key: crests over the first half, the
            // highest at the first colour; troughs over the second, the deepest at the last.
            let mut at = if height > 0.0 {
                0.5 - (height - FAINT) * 2.5
            } else {
                0.5 + (-height - FAINT / TROUGH) * 1.2
            };
            for &(spot, since) in &self.splashes {
                let age = ctx.t.saturating_sub(since).as_secs_f32() / splash;
                let near = (pos[0] - spot[0]).hypot(pos[1] - spot[1]) < 0.8;
                if near && 1.0 - age > level {
                    level = 1.0 - age;
                    at = 0.0;
                }
            }
            let a = alpha(level);
            if a > 0 {
                *px = Rgba::new(gradient::open(&self.colors, at), a);
            }
        }
        if self.moving || !self.splashes.is_empty() {
            next_frame(ctx.t)
        } else {
            Next::OnInput
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
