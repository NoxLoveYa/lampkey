//! Flakes that drift down, settle, build up and melt.

use std::f32::consts::TAU;

use led_core::{Rgb, dial::snowfall};

use super::super::{
    laps::{mix, turn},
    noise::hash,
    space::{positions, time},
    stepper::Stepper,
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds per simulation step, and the most steps one frame takes (speed 4 at 30 fps needs 4).
const STEP: f32 = 1.0 / 30.0;
const MAX_STEPS: u32 = 8;
/// Keys per flake, and the most flakes.
const AREA: f32 = 9.0;
const MAX_FLAKES: usize = 60;
/// Radius of a flake in key units: its full light, and where it ends.
const FLAKE: [f32; 2] = [0.25, 1.05];
/// Key units a flake is blown sideways per key it falls in full wind. It leaves the board this far beside it, out of
/// sight, and comes back at the other side.
const WIND: f32 = 1.2;
const BESIDE: f32 = 2.5;
/// Key units per second, for the slowest and the fastest flake.
const FALL: [f32; 2] = [0.8, 1.5];
/// The snow a flake leaves: rows high and key units wide to each side.
const PILE: f32 = 0.42;
const PILE_RADIUS: f32 = 1.7;
/// It melts once it is deep enough, down to `BARE` rows, at `MELT` rows a second.
const BARE: f32 = 0.06;
const MELT: f32 = 0.4;
/// Columns of snow per key unit, and the most of them.
const COLUMNS: f32 = 2.0;
const MAX_COLUMNS: usize = 64;

struct Flake {
    x: f32,
    y: f32,
    fall: f32,
    phase: f32,
}

pub(crate) struct Snowfall {
    colors: Vec<Rgb>,
    speed: f32,
    /// How many flakes, of the usual, and their radius.
    count: f32,
    flake: [f32; 2],
    /// The snow melts once it is this part of the board deep on average.
    deep: f32,
    /// Key units sideways per key a flake falls.
    wind: f32,
    steps: Stepper,
    size: [f32; 2],
    flakes: Vec<Flake>,
    /// Flakes made so far: the seed of the next.
    made: i64,
    /// Rows of snow, `COLUMNS` per key unit.
    snow: Vec<f32>,
    melting: bool,
}

impl Snowfall {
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
            count: dials.part(&snowfall::FLAKES),
            flake: FLAKE.map(|r| r * dials.part(&snowfall::SIZE)),
            deep: dials.part(&snowfall::DEEP),
            wind: WIND * dials.part(&snowfall::WIND),
            steps: Stepper::new(STEP, MAX_STEPS),
            size: [0.0; 2],
            flakes: Vec::new(),
            made: 0,
            snow: vec![0.0],
            melting: false,
        }
    }

    /// A new flake at `y`.
    fn make(&mut self, y: f32) -> Flake {
        self.made += 1;
        let r = |salt| hash(self.made, salt, 0);
        Flake {
            x: r(0) * self.size[0],
            y,
            fall: mix(FALL, r(1)),
            phase: r(2) * TAU,
        }
    }

    /// Starts over for a board of another size.
    fn fit(&mut self, size: [f32; 2]) {
        if self.size == size {
            return;
        }
        self.size = size;
        let columns = (size[0] * COLUMNS).ceil() as usize + 1;
        self.snow = vec![0.0; columns.clamp(1, MAX_COLUMNS)];
        self.flakes.clear();
        let count = ((size[0] * size[1] / AREA * self.count).ceil() as usize).clamp(1, MAX_FLAKES);
        for i in 0..count {
            let y = size[1] * (i as f32 / count as f32 * 1.3 - 0.4);
            let flake = self.make(y);
            self.flakes.push(flake);
        }
    }

    /// Rows of snow at `x`.
    fn depth(&self, x: f32) -> f32 {
        let at = (x * COLUMNS).max(0.0);
        let last = self.snow.len() - 1;
        let i = (at as usize).min(last);
        mix(
            [self.snow[i], self.snow[(i + 1).min(last)]],
            (at - i as f32).min(1.0),
        )
    }

    fn step(&mut self) {
        let [w, h] = self.size;
        // Deeper than it lies on average, or it would never melt.
        let heap = h * 0.7_f32.max(self.deep + 0.15);
        for i in 0..self.flakes.len() {
            self.flakes[i].y += self.flakes[i].fall * STEP;
            if self.wind != 0.0 {
                let x = self.flakes[i].x + self.flakes[i].fall * self.wind * STEP;
                self.flakes[i].x = (x + BESIDE).rem_euclid(w + 2.0 * BESIDE) - BESIDE;
            }
            let (x, y) = (self.flakes[i].x, self.flakes[i].y);
            if y < h - self.depth(x) - 0.3 {
                continue;
            }
            if !self.melting {
                for (c, snow) in self.snow.iter_mut().enumerate() {
                    let d = ((c as f32 / COLUMNS - x) / PILE_RADIUS).abs().min(1.0);
                    *snow = (*snow + PILE * (1.0 - d * d).powi(2)).min(heap);
                }
            }
            let above = -0.6 - 1.5 * hash(self.made, 9, 0);
            self.flakes[i] = self.make(above);
        }
        let mean = self.snow.iter().sum::<f32>() / self.snow.len() as f32;
        if self.melting {
            for snow in &mut self.snow {
                // Deep snow goes slower, so humps are the last to go.
                *snow = (*snow - MELT * STEP / (0.6 + *snow * 0.5)).max(0.0);
            }
            self.melting = mean > BARE;
        } else {
            self.melting = mean > h * self.deep;
        }
    }
}

impl Effect for Snowfall {
    /// Flakes and fresh snow are the first colour, deep snow the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fit(ctx.size);
        for _ in 0..self.steps.steps(ctx.dt, self.speed) {
            self.step();
        }
        let sway = turn(time(ctx, self.speed), 0.22);
        let h = self.size[1];
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            // Rows under the surface, at the middle of the key.
            let under = self.depth(x) - (h - y);
            let snow = smoothstep(-0.45, 0.45, under);
            let deep = (under / (h * 0.4)).clamp(0.0, 1.0);
            let mut level = snow * (0.6 - 0.4 * deep);
            let mut at = 0.25 + 0.75 * deep;
            for flake in &self.flakes {
                let dx = x - flake.x - 0.7 * (sway + flake.phase).sin();
                let light = 1.0 - smoothstep(self.flake[0], self.flake[1], dx.hypot(y - flake.y));
                if light > level {
                    (level, at) = (light, 0.4 * (1.0 - light));
                }
            }
            let cover = level.max(snow);
            let a = alpha(cover);
            if a > 0 {
                *px = Rgba::new(dim(gradient::open(&self.colors, at), level / cover), a);
            }
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snow_builds_up_and_melts_again() {
        let mut scene = Snowfall::new(Params::new(
            vec![Rgb::WHITE],
            1.0,
            led_core::Direction::Down,
        ));
        scene.fit([15.0, 5.0]);
        let (mut melts, mut deepest) = (0, 0.0_f32);
        for _ in 0..(300.0 / STEP) as usize {
            let before = scene.melting;
            scene.step();
            melts += usize::from(scene.melting && !before);
            deepest = scene.snow.iter().fold(deepest, |a, &b| a.max(b));
        }
        assert!((3..=15).contains(&melts), "{melts} thaws in 5 minutes");
        assert!((2.0..=3.5).contains(&deepest), "{deepest}");
    }

    /// However deep it may lie, it melts at some time, also while the wind blows flakes past the edges.
    #[test]
    fn snow_melts_at_both_ends_of_its_depth() {
        for deep in [0.0, 80.0] {
            let mut p = Params::new(vec![Rgb::WHITE], 1.0, led_core::Direction::Down);
            p.dials.set(snowfall::ALL, "deep", deep);
            p.dials.set(snowfall::ALL, "wind", -100.0);
            let mut scene = Snowfall::new(p);
            scene.fit([15.0, 5.0]);
            let mut melted = false;
            for _ in 0..(300.0 / STEP) as usize {
                scene.step();
                melted |= scene.melting;
                let beside = -BESIDE..=15.0 + BESIDE;
                assert!(scene.flakes.iter().all(|f| beside.contains(&f.x)));
            }
            assert!(melted, "{deep}");
        }
    }
}
