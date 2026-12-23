//! Reactive: the board is a window onto a sea just below its lower edge. A key pulls it like a moon: water
//! runs in from both sides and piles up to the key; let go, the hill falls and sloshes between the walls.

use led_core::{KeyState, Rgb, dial::tidal_pull};

use super::{
    super::touches::make_room,
    super::{
        space::{distance, events, positions},
        stepper::Stepper,
    },
    glow::{Glow, cover},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Spacing of the water columns in key units, and the most of them.
const CELL: f32 = 0.5;
const MAX_COLUMNS: usize = 64;
/// Seconds per simulation step, and the most steps one frame takes.
const STEP: f32 = 1.0 / 120.0;
const MAX_STEPS: u32 = 24;
/// Gravity and depth: together the speed of a wave squared, here 8 keys a second.
const GRAVITY: f32 = 22.0;
const DEPTH: f32 = 3.0;
/// Kept each second of the motion: how fast the sea calms.
const DRAG: f32 = 1.3;
/// Half the width of the hill under a key, key units, and how far it rises over the key.
const HILL: f32 = 1.9;
const OVER: f32 = 1.6;
/// The least it rises, for a key in the lowest rows.
const LEAST: f32 = 3.0;
/// The sea's own level over the lower edge, in rows: at rest, and while keys pull. How fast it comes in and
/// goes out, per second.
const LOW_TIDE: f32 = -0.9;
const HIGH_TIDE: f32 = 1.15;
const FLOOD: f32 = 7.0;
const EBB: f32 = 0.75;
/// Seconds a tap pulls.
const PULL: f32 = 0.38;
/// Motion below this is over.
const CALM: f32 = 0.2;
const MAX_PULLS: usize = 6;

/// A key that pulls the water.
struct Pull {
    pos: [f32; 2],
    held: bool,
    age: f32,
}

pub(crate) struct TidalPull {
    colors: Vec<Rgb>,
    speed: f32,
    /// Of the usual.
    high: f32,
    /// Half the width of the hill, key units.
    wide: f32,
    drag: f32,
    ebb: f32,
    steps: Stepper,
    /// Where the sea level is between `LOW_TIDE` and `HIGH_TIDE`.
    tide: f32,
    /// Height of the water over that level at each column, in rows.
    height: Vec<f32>,
    /// How fast it runs to the right between a column and the next.
    flow: Vec<f32>,
    /// Oldest first.
    pulls: Vec<Pull>,
    moving: bool,
}

impl TidalPull {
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
            high: dials.part(&tidal_pull::HEIGHT),
            wide: HILL * dials.part(&tidal_pull::WIDTH),
            drag: DRAG / dials.part(&tidal_pull::SLOSH),
            ebb: EBB / dials.part(&tidal_pull::STAY),
            steps: Stepper::new(STEP, MAX_STEPS),
            tide: LOW_TIDE,
            height: Vec::new(),
            flow: Vec::new(),
            pulls: Vec::with_capacity(MAX_PULLS),
            moving: false,
        }
    }

    /// Shallow water: slopes and pulls set it in motion, motion moves its height. The walls stop it.
    fn step(&mut self, rows: f32) {
        let count = self.pulls.len().max(1) as f32;
        for (i, flow) in self.flow.iter_mut().enumerate() {
            let x = (i as f32 + 0.5) * CELL;
            let slope = (self.height[i + 1] - self.height[i]) / CELL;
            let mut force = -GRAVITY * slope;
            for pull in &self.pulls {
                let d = pull.pos[0] - x;
                // A fresh pull is a jerk, so quick taps move water too.
                let jerk = 1.0 + 0.9 * (1.0 - pull.age / PULL).max(0.0);
                let hill = (rows - pull.pos[1] + OVER).max(LEAST) * jerk * self.high;
                // At rest under this pull the water stands `hill` high, falling off over `wide`.
                force += GRAVITY * hill / self.wide
                    * (-d.abs() / self.wide).exp()
                    * (d / 0.4).clamp(-1.0, 1.0)
                    / count.sqrt();
            }
            *flow += (force - *flow * self.drag) * STEP;
        }
        for i in 0..self.height.len() {
            let left = if i > 0 { self.flow[i - 1] } else { 0.0 };
            let right = self.flow.get(i).copied().unwrap_or(0.0);
            self.height[i] += DEPTH * (left - right) / CELL * STEP;
        }
        let (to, rate) = if self.pulls.is_empty() {
            (LOW_TIDE - 0.1, self.ebb)
        } else {
            (HIGH_TIDE, FLOOD)
        };
        self.tide += (to - self.tide) * rate * STEP;
        for pull in &mut self.pulls {
            pull.age += STEP;
        }
        self.pulls.retain(|p| p.held || p.age < PULL);
    }

    fn surface(&self, x: f32) -> f32 {
        let at = (x / CELL).clamp(0.0, (self.height.len() - 1) as f32);
        let i = (at as usize).min(self.height.len() - 2);
        self.tide + self.height[i] + (self.height[i + 1] - self.height[i]) * (at - i as f32)
    }
}

impl Effect for TidalPull {
    /// The surface shows the first colour, the deep the last. `Next`: `At` while the sea moves, then
    /// `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let [width, rows] = ctx.size;
        let columns = ((width / CELL).ceil() as usize + 1).clamp(2, MAX_COLUMNS);
        if self.height.len() != columns {
            self.height = vec![0.0; columns];
            self.flow = vec![0.0; columns - 1];
        }
        if self.moving {
            for _ in 0..self.steps.steps(ctx.dt, self.speed) {
                self.step(rows);
            }
            self.moving = !self.pulls.is_empty()
                || self.tide > LOW_TIDE
                || self.height.iter().any(|&h| h > CALM);
            if !self.moving {
                self.tide = LOW_TIDE;
                self.height.fill(0.0);
                self.flow.fill(0.0);
            }
        } else {
            self.steps.reset();
        }
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => {
                    self.pulls.retain(|p| p.pos != pos);
                    make_room(&mut self.pulls, MAX_PULLS, |p| p.held);
                    self.pulls.push(Pull {
                        pos,
                        held: true,
                        age: 0.0,
                    });
                    self.moving = true;
                }
                KeyState::Up => {
                    for pull in self.pulls.iter_mut().filter(|p| p.pos == pos) {
                        pull.held = false;
                    }
                }
            }
        }
        if !self.moving {
            return Next::OnInput;
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut glow = Glow::default();
            let deep = pos[1] - (rows - self.surface(pos[0]));
            // A bright line of foam on darker water.
            let foam = (1.0 - (deep - 0.25).abs() / 0.9).max(0.0);
            let water = cover(deep - 0.05);
            glow.add(water * (0.38 + 0.62 * foam), (deep - 0.2) / 2.4);
            for pull in &self.pulls {
                if distance(pull.pos, pos) < 0.7 {
                    let left = if pull.held {
                        1.0
                    } else {
                        1.0 - pull.age / PULL
                    };
                    glow.add(left, 0.0);
                }
            }
            glow.put_cooling(&self.colors, 0.85, px);
        }
        next_frame(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
