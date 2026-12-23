//! Reactive: the key tips over and takes its neighbours along, both ways down the row. At the end of the board
//! the run turns the corner: up a row on the left, down a row on the right. Then they stand up again.

use led_core::{Rgb, dial::dominoes};

use super::super::{canvas::Canvas, tone::gradient, touches::Touches};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0 from one tile to the next, and for each of them to stand up again after a hold.
const NEXT: f32 = 0.05;
const BACK: f32 = 0.028;
/// Seconds a tile lies at least, and to stand up.
const LIE: f32 = 0.42;
const RISE: f32 = 0.22;
/// More than this many presses at once drop the oldest.
const MAX_RUNS: usize = 10;

pub(crate) struct Dominoes {
    colors: Vec<Rgb>,
    speed: f32,
    /// Tiles a lone press takes down on each side.
    run: f32,
    next: f32,
    /// Light of a tile that lies.
    lying: f32,
    lie: f32,
    runs: Touches,
    canvas: Canvas,
}

impl Dominoes {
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
            run: dials.get(&dominoes::RUN),
            next: NEXT * dials.part(&dominoes::NEXT),
            lying: dials.part(&dominoes::LYING),
            lie: LIE * dials.part(&dominoes::STAY),
            runs: Touches::new(MAX_RUNS),
            canvas: Canvas::new(),
        }
    }
}

/// How many tiles from the pressed one the key at `[x, y]` falls, on a board `width` wide. `None` when the run
/// never gets there.
fn along(from: [f32; 2], [x, y]: [f32; 2], width: f32) -> Option<f32> {
    let row = y - from[1];
    if row.abs() < 0.5 {
        Some((x - from[0]).abs())
    } else if row.abs() < 1.5 {
        Some(if row < 0.0 {
            from[0] + x
        } else {
            2.0 * width - from[0] - x
        })
    } else {
        None
    }
}

impl Effect for Dominoes {
    /// A tile hits in the first colour and lies in the ones after it, the last at the end of the run.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let (next, lie) = (self.next, self.lie);
        let life = self.run * next + lie + RISE;
        self.runs.take(ctx);
        self.runs
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < life));
        self.canvas.begin(ctx);
        for run in self.runs.iter() {
            let n = run.times(ctx.t, self.speed);
            let reach = self.run * run.room * run.room;
            self.canvas.paint(|pos| {
                let tile = along(run.pos, pos, ctx.size[0]).filter(|&d| d < reach)?;
                let fell = n.age - tile * next;
                if fell < 0.0 {
                    return None;
                }
                // Held, they stay down; let go, they stand up from the far end back to the key.
                let up = n.gone.map_or(0.0, |_| {
                    let stand = (n.held + (reach - tile) * BACK).max(tile * next + lie);
                    ((n.age - stand) / RISE).clamp(0.0, 1.0)
                });
                let far = tile / reach;
                // It comes down hard: a hit, then it lies dim.
                let hit = (-(fell - 0.03).max(0.0) / 0.07).exp() * (0.6 + fell / 0.05).min(1.0);
                let lying = self.lying * run.room * run.room;
                let level = hit.max(lying) * (1.0 - far * far * 0.8) * (1.0 - up);
                let hue = (1.0 - hit * hit) * (0.4 + 0.6 * far);
                Some((level, gradient::open(&self.colors, hue)))
            });
            let glow = n.gone.map_or(1.0, |g| (1.0 - g / 0.3).max(0.0));
            let color = gradient::open(&self.colors, 0.5 * (1.0 - glow));
            self.canvas.dot(run.pos, 0.98, 0.9 * glow, color);
        }
        self.canvas.show(out);
        self.runs.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_turns_the_corner_at_both_ends() {
        let from = [4.5, 2.5];
        assert_eq!(along(from, [7.5, 2.5], 15.0), Some(3.0));
        // Left end, then up a row: 4.5 there and 1.5 back.
        assert_eq!(along(from, [1.5, 1.5], 15.0), Some(6.0));
        // Right end, then down a row.
        assert_eq!(along(from, [13.5, 3.5], 15.0), Some(12.0));
        assert_eq!(along(from, [4.5, 0.5], 15.0), None);
    }
}
