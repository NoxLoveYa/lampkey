//! Reactive: ink on wet paper. Each press drops one of the colours; it creeps outward unevenly, as the paper
//! lets it, mixes where it meets another one, and thins out. A held key keeps bleeding.

use led_core::{KeyState, Rgb, dial::ink_bloom};

use super::{
    super::{
        field::Field,
        noise::noise,
        space::{events, positions},
        stepper::Stepper,
        tone::{alpha, gradient, smoothstep},
    },
    glow::seconds,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Spacing of the paper's cells in key units.
const CELL: f32 = 0.5;
/// Seconds per simulation step, and the most steps one frame takes.
const STEP: f32 = 1.0 / 60.0;
const MAX_STEPS: u32 = 12;
/// A drop: its radius in key units and its ink; ink per second under a held key, up to `SOAKED` in a cell.
const DROP_RADIUS: f32 = 1.2;
const DROP: f32 = 4.2;
const BLEED: f32 = 14.0;
const SOAKED: f32 = 3.4;
/// How fast ink creeps. It moves by the difference of the squares, so a blot has an edge that walks.
const CREEP: f32 = 0.2;
/// Ink lost per second: a share, and a fixed amount that eats thin ink away.
const FADE: f32 = 0.95;
const DRY: f32 = 0.05;
/// Ink below `FAINT` is dark, above `THICK` fully lit.
const FAINT: f32 = 0.06;
const THICK: f32 = 0.6;
/// How far along the colour list the next drop is: neighbours in time are close in colour.
const NEXT_INK: f32 = 0.19;
/// Seconds after a drop until the next one is full again, and the least it is in fast typing.
const REFILL: f32 = 0.4;
const LEAST: f32 = 0.28;

pub(crate) struct InkBloom {
    colors: Vec<Rgb>,
    speed: f32,
    /// Of the usual.
    size: f32,
    creep: f32,
    fade: f32,
    dry: f32,
    ink: Field,
    /// Ink times its place in the colour list, so inks mix by amount.
    tint: Field,
    /// How well each cell lets ink through.
    paper: Vec<f32>,
    steps: Stepper,
    /// Keys that are down, with their ink's place in the colour list.
    held: Vec<([f32; 2], f32)>,
    /// Where the next drop is on its way along the colour list and back, `0.0..1.0`.
    turn: f32,
    /// How full the next drop is, up to 1.
    load: f32,
    wet: bool,
}

/// Keys that can bleed at once: ten fingers.
const MAX_HELD: usize = 10;

impl InkBloom {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let stay = dials.part(&ink_bloom::STAY);
        Self {
            colors,
            speed,
            size: dials.part(&ink_bloom::SIZE),
            creep: CREEP * dials.part(&ink_bloom::CREEP),
            fade: FADE / stay,
            dry: DRY / stay,
            ink: Field::new(CELL),
            tint: Field::new(CELL),
            paper: Vec::new(),
            steps: Stepper::new(STEP, MAX_STEPS),
            held: Vec::with_capacity(MAX_HELD),
            turn: 0.0,
            load: 1.0,
            wet: false,
        }
    }

    fn drop_ink(&mut self, pos: [f32; 2], hue: f32, amount: f32) {
        let radius = DROP_RADIUS * self.size;
        self.ink.bump(pos, radius, amount);
        self.tint.bump(pos, radius, amount * hue);
    }

    /// Ink flows to each neighbour with less of it, its colour with it; then all of it dries a little.
    fn step(&mut self) {
        for i in 0..self.held.len() {
            let (pos, hue) = self.held[i];
            if self.ink.sample(pos) < SOAKED {
                self.drop_ink(pos, hue, BLEED * STEP);
            }
        }
        let (cols, rows) = (self.ink.cols(), self.ink.rows());
        for y in 0..rows {
            for x in 0..cols {
                let here = y * cols + x;
                let right = (x + 1 < cols).then_some(here + 1);
                let below = (y + 1 < rows).then_some(here + cols);
                for there in [right, below].into_iter().flatten() {
                    self.flow(here, there);
                }
            }
        }
        let keep = 1.0 - self.fade * STEP;
        for (ink, tint) in self.ink.values_mut().iter_mut().zip(self.tint.values_mut()) {
            let left = (*ink * keep - self.dry * STEP).max(0.0);
            *tint = if *ink > 0.0 { *tint * left / *ink } else { 0.0 };
            *ink = left;
        }
    }

    fn flow(&mut self, a: usize, b: usize) {
        let ink = self.ink.values_mut();
        let (from, to) = if ink[a] > ink[b] { (a, b) } else { (b, a) };
        let (high, low) = (ink[from], ink[to]);
        if high <= 0.0 {
            return;
        }
        let through = self.creep * self.paper[to];
        // A fifth at most: a cell has four neighbours and must not go below empty.
        let moved = (through * (high * high - low * low)).min(high * 0.2);
        ink[from] -= moved;
        ink[to] += moved;
        let tint = self.tint.values_mut();
        let color = tint[from] * moved / high;
        tint[from] -= color;
        tint[to] += color;
    }
}

/// Rough paper: patches that drink fast between patches that hardly do.
fn paper(field: &Field) -> Vec<f32> {
    (0..field.rows())
        .flat_map(|y| (0..field.cols()).map(move |x| (x, y)))
        .map(|(x, y)| {
            let [px, py] = field.point(x, y).map(f64::from);
            0.04 + 1.9 * smoothstep(0.34, 0.72, noise(px * 0.95 + 5.2, py * 1.05 + 9.1, 3.5))
        })
        .collect()
}

impl Effect for InkBloom {
    /// The ink decides the light, what dropped it the colour. `Next`: `At` while the paper is wet, then
    /// `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.ink.fit(ctx.size);
        self.tint.fit(ctx.size);
        if self.paper.len() != self.ink.values().len() {
            self.paper = paper(&self.ink);
        }
        if self.wet {
            for _ in 0..self.steps.steps(ctx.dt, self.speed) {
                self.step();
            }
            self.wet = !self.held.is_empty() || self.ink.values().iter().any(|&ink| ink > FAINT);
            if !self.wet {
                self.ink.values_mut().fill(0.0);
                self.tint.values_mut().fill(0.0);
            }
        } else {
            self.steps.reset();
        }
        self.load = (self.load + seconds(ctx, self.speed) / REFILL * (1.0 - LEAST)).min(1.0);
        for (ev, pos) in events(ctx) {
            self.held.retain(|&(held, _)| held != pos);
            if ev.state == KeyState::Down {
                // There and back again along the list, so it never jumps.
                let hue = 1.0 - (1.0 - self.turn * 2.0).abs();
                self.turn = (self.turn + NEXT_INK / 2.0) % 1.0;
                self.drop_ink(pos, hue, DROP * self.size * self.load);
                self.load = LEAST;
                if self.held.len() < MAX_HELD {
                    self.held.push((pos, hue));
                }
                self.wet = true;
            }
        }
        if !self.wet {
            return Next::OnInput;
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let ink = self.ink.sample(pos);
            let a = alpha(smoothstep(FAINT, THICK, ink).powf(1.3));
            if a > 0 {
                let hue = self.tint.sample(pos) / ink;
                *px = Rgba::new(gradient::open(&self.colors, hue), a);
            }
        }
        next_frame(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
