//! Reactive: each press is a drop into a small pool. A height field carries the rings, so they cross,
//! add up and come back from the edges. A held key keeps a puddle and sends a weak ring each second.

use std::time::Duration;

use led_core::{KeyId, KeyState, Rgb, dial::water_drop};

use super::super::{
    field::Field,
    space::{distance, events, positions},
    stepper::Stepper,
    tone::{alpha, gradient, smoothstep},
    touches::make_room,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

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
/// The height of a drop. A release lifts a smaller one, and a held key drops weak ones.
const DROP: f32 = 1.0;
const LIFT: f32 = -0.4;
const WEAK: f32 = 0.45;
/// Seconds between those, at any speed above 1: more often would strobe.
const EVERY: f32 = 1.0;
/// The puddle on a held key: its light, and where it ends, key units.
const PUDDLE: f32 = 0.85;
const PUDDLE_EDGE: [f32; 2] = [0.4, 1.7];
/// Heights below `FAINT` are dark, above `FULL` fully lit.
const FAINT: f32 = 0.028;
const FULL: f32 = 0.19;
/// Seconds the pressed key itself glows at speed 1.0.
const SPLASH: f32 = 0.22;
/// More than this many splashes at once drop the oldest.
const MAX_SPLASHES: usize = 16;

pub(crate) struct WaterDrop {
    colors: Vec<Rgb>,
    speed: f32,
    /// Radius of a drop, key units.
    size: f32,
    /// `DAMP` and `LEAK`.
    keep: [f32; 2],
    /// A trough is this much as bright as a crest.
    trough: f32,
    /// Heights now, and one step ago: the difference is the motion.
    now: Field,
    before: Field,
    steps: Stepper,
    /// The keys still splashing, and since when; oldest first.
    splashes: Vec<([f32; 2], Duration)>,
    /// The keys that went down on this board, newest last: only their release lifts the water. A scene made new
    /// while a key is down stays dark when it comes up.
    down: Vec<(KeyId, [f32; 2])>,
    /// Seconds until the newest of them sends its next ring.
    due: f32,
    /// False once the pool is flat: nothing is simulated then.
    moving: bool,
}

impl WaterDrop {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let life = dials.part(&water_drop::LIFE);
        Self {
            colors,
            speed,
            size: dials.get(&water_drop::SIZE),
            keep: [DAMP, LEAK].map(|kept| kept.powf(1.0 / life)),
            trough: dials.part(&water_drop::TROUGH),
            now: Field::new(CELL),
            before: Field::new(CELL),
            steps: Stepper::new(STEP, MAX_STEPS),
            splashes: Vec::with_capacity(MAX_SPLASHES),
            down: Vec::new(),
            due: 0.0,
            moving: false,
        }
    }

    /// One step of the wave equation. The edges reflect: a point outside reads as the edge itself.
    fn step(&mut self) {
        let (cols, rows) = (self.now.cols(), self.now.rows());
        let [damp, leak] = self.keep;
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
                *last = (here + (here - *last) * damp + WAVE * (around - 4.0 * here)) * leak;
            }
        }
        std::mem::swap(&mut self.now, &mut self.before);
    }

    /// Into both fields: a drop starts at rest and splits into a ring.
    fn drop_at(&mut self, pos: [f32; 2], height: f32) {
        self.now.bump(pos, self.size, height);
        self.before.bump(pos, self.size, height);
        self.moving = true;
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
    /// moves or a key is held, then `OnInput`.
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
        self.due -= ctx.dt.as_secs_f32();
        if let Some(&(_, pos)) = self.down.last().filter(|_| self.due <= 0.0) {
            self.drop_at(pos, WEAK);
            self.due = EVERY / self.speed.min(1.0);
        }
        for (ev, pos) in events(ctx) {
            let key = ev.key.base();
            let height = match ev.state {
                KeyState::Down => {
                    self.down.retain(|&(k, _)| k != key);
                    self.down.push((key, pos));
                    self.due = EVERY / self.speed.min(1.0);
                    make_room(&mut self.splashes, MAX_SPLASHES, |_| false);
                    self.splashes.push((pos, ev.t));
                    DROP
                }
                KeyState::Up => {
                    let Some(i) = self.down.iter().position(|&(k, _)| k == key) else {
                        continue;
                    };
                    self.down.remove(i);
                    LIFT
                }
            };
            self.drop_at(pos, height);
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
            // Troughs are dimmer than crests: rings read as bright and dim bands.
            let strength = height.max(-height * self.trough);
            let mut level = smoothstep(FAINT, FULL, strength);
            // Where in the colour list, over the heights that light a key: crests over the first half, the
            // highest at the first colour; troughs over the second, the deepest at the last.
            let mut at = if height > 0.0 {
                0.5 - (height - FAINT) * 2.5
            } else {
                0.5 + (-height - FAINT / self.trough) * 1.2
            };
            for &(_, key) in &self.down {
                let d = distance(pos, key);
                let [inner, outer] = PUDDLE_EDGE;
                let puddle = PUDDLE * (1.0 - smoothstep(inner, outer, d));
                if puddle > level {
                    (level, at) = (puddle, 0.1 + 0.3 * d);
                }
            }
            for &(spot, since) in &self.splashes {
                let age = ctx.t.saturating_sub(since).as_secs_f32() / splash;
                let near = distance(pos, spot) < 0.8;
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
        if self.moving || !self.splashes.is_empty() || !self.down.is_empty() {
            next_frame(ctx.t)
        } else {
            Next::OnInput
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
