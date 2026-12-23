//! Cells that grow, press against each other and divide, with dark walls between them.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use led_core::{Rgb, dial::slime_cells};

use super::super::{
    laps::mix,
    noise::hash,
    space::positions,
    stepper::Stepper,
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds per simulation step, and the most steps one frame takes (speed 4 at 30 fps needs 4).
const STEP: f32 = 1.0 / 30.0;
const MAX_STEPS: u32 = 8;
/// Radius at which a cell divides, in key units, and how fast it grows to it, in key units per second.
const RIPE: f32 = 2.5;
const GROW: [f32; 2] = [0.12, 0.26];
/// Key units of board per cell when it is crowded, and the most cells.
const AREA: f32 = 10.0;
const MAX_CELLS: usize = 24;
/// How hard cells push each other apart, per second.
const PUSH: f32 = 3.2;
/// Seconds a dying cell takes to go dark, and a daughter to light up.
const FADE: f32 = 1.4;
/// Width of the walls in key units.
const WALL: f32 = 1.25;

#[derive(Debug, Clone, Copy)]
struct Cell {
    pos: [f32; 2],
    radius: f32,
    grow: f32,
    /// Its place in the colour list.
    hue: f32,
    /// Brightness, on its way to 1, or to 0 when it dies.
    life: f32,
    dying: bool,
}

pub(crate) struct SlimeCells {
    colors: Vec<Rgb>,
    speed: f32,
    /// How many cells, of the usual. More of them are smaller.
    count: f32,
    /// Width of the walls in key units.
    wall: f32,
    /// How fast a cell grows, key units per second.
    grow: [f32; 2],
    steps: Stepper,
    size: [f32; 2],
    /// Oldest first.
    cells: Vec<Cell>,
    /// Divisions so far: the seed of the next.
    made: i64,
}

impl SlimeCells {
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
            count: dials.part(&slime_cells::CELLS),
            wall: WALL * dials.part(&slime_cells::GAP),
            grow: GROW.map(|rate| rate * dials.part(&slime_cells::GROW)),
            steps: Stepper::new(STEP, MAX_STEPS),
            size: [0.0; 2],
            cells: Vec::new(),
            made: 0,
        }
    }

    /// Starts over with a few cells for a board of another size.
    fn fit(&mut self, size: [f32; 2]) {
        if self.size == size {
            return;
        }
        self.size = size;
        self.cells.clear();
        let count = (size[0] / 3.6 * self.count).ceil().clamp(1.0, 8.0);
        for i in 0..count as i64 {
            self.cells.push(Cell {
                pos: [
                    (i as f32 + 0.3 + 0.4 * hash(i, 0, 1)) * size[0] / count,
                    size[1] * (0.25 + 0.5 * hash(i, 1, 1)),
                ],
                radius: mix([1.1, 1.9], hash(i, 2, 1)) / self.count.sqrt(),
                grow: mix(self.grow, hash(i, 3, 1)),
                hue: i as f32 / count,
                life: 1.0,
                dying: false,
            });
        }
    }

    /// The most cells this board holds before old ones die.
    fn crowd(&self) -> usize {
        ((self.size[0] * self.size[1] / AREA * self.count) as usize).clamp(2, MAX_CELLS - 1)
    }

    fn step(&mut self) {
        self.cells.retain(|c| !c.dying || c.life > 0.0);
        for cell in &mut self.cells {
            let way = if cell.dying { -1.0 } else { 1.0 };
            cell.life = (cell.life + way * STEP / FADE).clamp(0.0, 1.0);
            cell.radius += if cell.dying { -0.5 } else { cell.grow } * STEP;
        }
        self.push_apart();
        let ripe = RIPE / self.count.sqrt();
        if let Some(i) = self
            .cells
            .iter()
            .position(|c| !c.dying && c.radius > ripe)
            .filter(|_| self.cells.len() < MAX_CELLS)
        {
            self.divide(i);
        }
        let living = self.cells.iter().filter(|c| !c.dying).count();
        let dying = self.cells.len() - living;
        if living > self.crowd()
            && dying < 2
            && let Some(oldest) = self.cells.iter_mut().find(|c| !c.dying)
        {
            oldest.dying = true;
        }
    }

    /// Cells that overlap push each other away, and the edges push back.
    fn push_apart(&mut self) {
        for i in 0..self.cells.len() {
            let me = self.cells[i];
            let mut push = [0.0, 0.0];
            for (j, other) in self.cells.iter().enumerate() {
                let (dx, dy) = (me.pos[0] - other.pos[0], me.pos[1] - other.pos[1]);
                let d = dx.hypot(dy);
                let overlap = (me.radius + other.radius) * 0.92 - d;
                if i != j && overlap > 0.0 {
                    let d = d.max(0.05);
                    push = [push[0] + dx / d * overlap, push[1] + dy / d * overlap];
                }
            }
            for (axis, push) in push.into_iter().enumerate() {
                let (pos, size) = (&mut self.cells[i].pos[axis], self.size[axis]);
                *pos += (push * PUSH * STEP).clamp(-0.1, 0.1);
                // A cell may hang over the edge by half.
                let rim = (me.radius * 0.5).min(size * 0.5);
                *pos += (pos.clamp(rim, size - rim) - *pos) * 0.1;
            }
        }
    }

    /// Two daughters with together the area of the mother, a little apart. They go to the young end.
    fn divide(&mut self, i: usize) {
        let mother = self.cells.remove(i);
        self.made += 1;
        // Along the board more often than across: there is more room.
        let angle = (hash(self.made, 0, 2) - 0.5) * TAU * 0.3;
        for side in [-1.0, 1.0] {
            let salt = side as i64 + 5;
            self.cells.push(Cell {
                pos: [
                    mother.pos[0] + side * 0.45 * angle.cos(),
                    mother.pos[1] + side * 0.45 * angle.sin(),
                ],
                radius: mother.radius * FRAC_1_SQRT_2,
                grow: mix(self.grow, hash(self.made, salt, 2)),
                hue: mother.hue + side * 0.09,
                ..mother
            });
        }
    }
}

impl Effect for SlimeCells {
    /// Every cell has its own colour from the list; daughters drift away from the mother's.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fit(ctx.size);
        for _ in 0..self.steps.steps(ctx.dt, self.speed) {
            self.step();
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            // Distance to the skin of the nearest cell and of the next.
            let (mut first, mut second, mut nearest) = (f32::MAX, f32::MAX, None);
            for cell in &self.cells {
                let d = (x - cell.pos[0]).hypot(y - cell.pos[1]) - cell.radius;
                if d < first {
                    (first, second, nearest) = (d, first, Some(cell));
                } else if d < second {
                    second = d;
                }
            }
            *px = Rgba::opaque(nearest.map_or(Rgb::BLACK, |cell| {
                let wall = smoothstep(0.1, self.wall, second - first);
                let skin = 1.0 - smoothstep(-0.45, 0.3, first);
                // Bright in the middle, like light through a drop.
                let core = (-first / cell.radius).clamp(0.0, 1.0);
                let level = wall * skin * (0.35 + 0.65 * smoothstep(0.0, 0.7, core)) * cell.life;
                dim(
                    gradient::looped(&self.colors, cell.hue - core * 0.05),
                    level,
                )
            }));
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_divide_for_ever_and_never_overrun_the_board() {
        for size in [[15.0, 5.0], [23.0, 6.5], [1.0, 1.0]] {
            let mut scene = SlimeCells::new(Params::new(
                vec![Rgb::WHITE],
                1.0,
                led_core::Direction::Right,
            ));
            scene.fit(size);
            for _ in 0..(300.0 / STEP) as usize {
                scene.step();
                assert!((1..=MAX_CELLS).contains(&scene.cells.len()));
                for cell in &scene.cells {
                    assert!((-1.5..=size[0] + 1.5).contains(&cell.pos[0]));
                    assert!((-1.5..=size[1] + 1.5).contains(&cell.pos[1]));
                }
            }
            assert!(scene.made > 20, "{size:?}: {} divisions", scene.made);
        }
    }
}
