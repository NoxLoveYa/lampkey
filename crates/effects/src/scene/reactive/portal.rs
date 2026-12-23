//! Reactive: a press opens two linked rings, one at the key and one half a board away in the mirrored row. Bolts
//! of light dive into the first and come out of the second, for as long as the key is down.

use led_core::Rgb;

use super::super::{canvas::Canvas, space::heading, tone::smoothstep, touches::Touches};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0: a pair stays open this long at least, then closes.
const OPEN: f32 = 0.85;

const CLOSE: f32 = 0.3;
/// Seconds between bolts, and before the first.
const EVERY: f32 = 0.5;
const FIRST: f32 = 0.05;
/// A bolt: key units per second, its way on each side, its length.
const PACE: f32 = 17.0;
const WAY: f32 = 4.5;
const LENGTH: f32 = 2.0;
/// More than this many pairs at once drop the oldest.
const MAX_PAIRS: usize = 8;

pub(crate) struct Portal {
    colors: Vec<Rgb>,
    speed: f32,
    /// Where the bolts fly.
    way: [f32; 2],
    pairs: Touches,
    canvas: Canvas,
}

impl Portal {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            way: heading(direction),
            pairs: Touches::new(MAX_PAIRS),
            canvas: Canvas::new(),
        }
    }
}

/// The other end of a portal: half a board on, round the edge, in the mirrored row.
fn partner([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 2] {
    [(x + w / 2.0).rem_euclid(w.max(1.0)), h - y]
}

impl Effect for Portal {
    /// The way in is one colour, the way out the next of the list: the first pair of neighbours, then the next
    /// press takes the next one. A bolt changes colour on its way through.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.pairs.take(ctx);
        self.pairs
            .retain(ctx.t, self.speed, |n| n.age < n.held.max(OPEN) + CLOSE);
        self.canvas.begin(ctx);
        let steps = self.colors.len().saturating_sub(1).max(1);
        let mut pairs = self.pairs.iter().peekable();
        while let Some(pair) = pairs.next() {
            let n = pair.times(ctx.t, self.speed);
            // The next press shuts it early: fast typing never fills the board with rings.
            let next = pairs
                .peek()
                .map_or(f32::MIN, |p| p.times(ctx.t, self.speed).age);
            let gates = [pair.pos, partner(pair.pos, ctx.size)];
            let from = pair.order as usize % steps;
            let ends = [from, from + 1].map(|i| {
                let i = i.min(self.colors.len().saturating_sub(1));
                self.colors.get(i).copied().unwrap_or(Rgb::BLACK)
            });
            let shut = match n.gone {
                Some(gone) => {
                    let since = (n.age - n.held.max(OPEN)).max(next.min(gone));
                    smoothstep(0.0, CLOSE, since)
                }
                None => 0.0,
            };
            for (i, (gate, color)) in gates.into_iter().zip(ends).enumerate() {
                // The far end opens a moment later.
                let open = smoothstep(0.0, 0.14, n.age - 0.06 * i as f32) * (1.0 - shut);
                let radius = 1.2 * open;
                // It turns no faster above speed 1.
                let age = n.age / self.speed.max(1.0);
                let turn = if i == 0 { age } else { -age } * 8.0;
                self.canvas.paint(|[x, y]| {
                    let (dx, dy) = (x - gate[0], y - gate[1]);
                    let r = dx.hypot(dy);
                    if r > 2.2 {
                        return None;
                    }
                    // A ring with a brighter part that runs round it.
                    let ring = smoothstep(0.75, 0.1, (r - radius).abs());
                    let run = 0.5 + 0.5 * (dy.atan2(dx) - turn).cos();
                    let level = ring * open * (0.3 + 0.6 * run * run) * (0.6 + 0.4 * pair.room);
                    Some((level, color))
                });
            }
            let flare = (1.0 - n.age / 0.2).max(0.0);
            self.canvas.dot(pair.pos, 1.0, flare, ends[0]);
            // Real seconds: more often at a high speed would be a strobe on a held key.
            let every = EVERY * self.speed.max(1.0);
            let last = ((n.held - FIRST) / every).max(0.0) as i64;
            let first = ((n.age - FIRST - (2.0 * WAY + LENGTH) / PACE) / every)
                .ceil()
                .max(0.0) as i64;
            for k in first..=last {
                // From `-WAY` to 0 it flies at the first ring, from 0 to `WAY` away from the second.
                let head = (n.age - FIRST - k as f32 * every) * PACE - WAY;
                for (gate, color, from, to) in [
                    (gates[0], ends[0], -WAY, 0.0),
                    (gates[1], ends[1], 0.0, WAY),
                ] {
                    let (a, b) = ((head - LENGTH).clamp(from, to), head.clamp(from, to));
                    if b - a < 0.01 {
                        continue;
                    }
                    let place = |s: f32| [gate[0] + self.way[0] * s, gate[1] + self.way[1] * s];
                    let fade = (1.0 - 0.6 * (head.abs() / WAY).min(1.0)) * (1.0 - shut);
                    self.canvas
                        .streak(place(a), place(b), 0.75, [0.1, 0.95 * fade], color);
                }
            }
        }
        self.canvas.show(out);
        self.pairs.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_far_end_is_half_a_board_away_and_mirrored() {
        assert_eq!(partner([2.0, 0.5], [15.0, 5.0]), [9.5, 4.5]);
        assert_eq!(partner([9.5, 2.5], [15.0, 5.0]), [2.0, 2.5]);
    }
}
