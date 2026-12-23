//! Reactive: the key splits the board. Its column breaks in two, and both halves race off along the row, bent
//! into arrowheads by their own speed. A held key keeps the cross lit; let go, it fires once more.

use led_core::{Rgb, dial::shockwave};

use super::super::{
    canvas::Canvas,
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0 a front lives, and a hold that is worth a second one.
const LIFE: f32 = 1.0;
const LONG: f32 = 0.4;
/// Key units per second a front starts with; it slows down over `SLOW` seconds.
const START: f32 = 26.0;
const SLOW: f32 = 0.55;
/// More than this many presses at once drop the oldest.
const MAX_WAVES: usize = 12;

/// A front, from the settings: shares of the usual.
#[derive(Clone, Copy)]
struct Front {
    reach: f32,
    bend: f32,
    wake: f32,
}

pub(crate) struct Shockwave {
    colors: Vec<Rgb>,
    speed: f32,
    front: Front,
    waves: Touches,
    canvas: Canvas,
}

impl Shockwave {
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
            front: Front {
                reach: dials.part(&shockwave::REACH),
                bend: dials.part(&shockwave::BEND),
                wake: dials.part(&shockwave::WAKE),
            },
            waves: Touches::new(MAX_WAVES),
            canvas: Canvas::new(),
        }
    }
}

/// Both fronts from `pos`, `age` seconds old.
fn fronts(canvas: &mut Canvas, colors: &[Rgb], front: Front, pos: [f32; 2], age: f32, room: f32) {
    if !(0.0..LIFE).contains(&age) {
        return;
    }
    let tip = START * front.reach * SLOW * (1.0 - (-age / SLOW).exp());
    // Straight at first, then the outer rows fall behind.
    let bend = 1.25 * front.bend * (1.0 - (-age / 0.13).exp());
    // In fast typing a front dies after a few keys, or they would fill the board.
    let power = (1.0 - age / LIFE)
        * smoothstep(1.0, 0.45, tip / ((1.5 + 14.0 * room * room) * front.reach));
    // Without a wake the front still covers the key it is on.
    let wakes = [1.6, 0.7].map(|long| (long * front.wake).max(0.25));
    canvas.paint(|[x, y]| {
        let (dx, dy) = ((x - pos[0]).abs(), (y - pos[1]).abs());
        let behind = tip - bend * dy - dx;
        // Sharp in front, a short wake behind; the row of the key keeps a longer one.
        let edge = smoothstep(-0.8, 0.0, behind);
        let wake = (-behind.max(0.0) / if dy < 0.5 { wakes[0] } else { wakes[1] }).exp();
        let level = edge * wake * power;
        (level > 0.02).then(|| {
            let hue = behind.max(0.0) / 3.0 + 0.6 * (1.0 - level);
            (level, gradient::open(colors, hue))
        })
    });
}

impl Effect for Shockwave {
    /// The edge of a front is the first colour, its wake runs to the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.waves.take(ctx);
        self.waves
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < LIFE));
        self.canvas.begin(ctx);
        let colors = &self.colors;
        for wave in self.waves.iter() {
            let n = wave.times(ctx.t, self.speed);
            fronts(
                &mut self.canvas,
                colors,
                self.front,
                wave.pos,
                n.age,
                wave.room,
            );
            if let Some(gone) = n.gone.filter(|_| n.held > LONG) {
                fronts(
                    &mut self.canvas,
                    colors,
                    self.front,
                    wave.pos,
                    gone,
                    wave.room,
                );
            }
            let hold = n.gone.map_or(1.0, |g| (1.0 - g / 0.15).max(0.0));
            // The cross draws together while it waits: from the whole board to a few keys.
            let cross = 0.45 * hold * smoothstep(0.15, 0.5, n.held);
            let arm = 2.0 + 9.0 * (-n.held / 1.2).exp();
            if cross > 0.0 {
                self.canvas.paint(|[x, y]| {
                    let (dx, dy) = ((x - wave.pos[0]).abs(), (y - wave.pos[1]).abs());
                    let line = smoothstep(0.75, 0.2, dy) * (1.0 - dx / arm).max(0.0)
                        + smoothstep(0.75, 0.2, dx) * (1.0 - dy / 3.5).max(0.0);
                    Some((cross * line, gradient::open(colors, 0.3 + dx / arm)))
                });
            }
            let glow = n.gone.map_or(1.0, |g| (1.0 - g / 0.35).max(0.0));
            let color = gradient::open(colors, 0.6 * (1.0 - glow));
            self.canvas.dot(wave.pos, 1.0, 0.95 * glow * glow, color);
        }
        self.canvas.show(out);
        self.waves.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
