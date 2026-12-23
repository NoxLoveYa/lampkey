//! Reactive: the press and its mirror image in the other half of the board step across it together, each copy
//! smaller and weaker than the last. Held, the call repeats.

use led_core::{Rgb, dial::echo};

use super::super::{canvas::Canvas, tone::gradient, touches::Touches};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0 between two echoes, for one to fade, and between two calls while held.
const HOP: f32 = 0.17;
const FADE: f32 = 0.5;
const AGAIN: f32 = 1.25;
/// What each echo keeps of the light of the one before.
const WEAKER: f32 = 0.84;
/// More than this many presses at once drop the oldest.
const MAX_CALLS: usize = 12;

pub(crate) struct Echo {
    colors: Vec<Rgb>,
    speed: f32,
    echoes: i64,
    /// Radius of the first, and what each echo keeps of the size of the one before.
    radius: f32,
    smaller: f32,
    hop: f32,
    calls: Touches,
    canvas: Canvas,
}

impl Echo {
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
            echoes: dials.get(&echo::ECHOES) as i64,
            radius: dials.get(&echo::SIZE),
            smaller: dials.part(&echo::KEEP),
            hop: HOP * dials.part(&echo::GAP),
            calls: Touches::new(MAX_CALLS),
            canvas: Canvas::new(),
        }
    }
}

/// Where echo `i` of `echoes` of a press at `pos` sounds on a board of `size`, on its own side; the other copy is its mirror
/// image through the middle. They end in the middle, those of a key near the middle at the edge.
fn answer(pos: [f32; 2], (i, echoes): (i64, i64), size: [f32; 2]) -> [f32; 2] {
    let (dx, dy) = (pos[0] - size[0] / 2.0, pos[1] - size[1] / 2.0);
    let half = size[0] / 2.0;
    let end = if dx.abs() > half / 2.0 {
        0.5
    } else {
        half - 0.5
    };
    let away = dx.abs() + (end - dx.abs()) * i as f32 / echoes as f32;
    [
        size[0] / 2.0 + if dx < 0.0 { -away } else { away },
        size[1] / 2.0 + dy,
    ]
}

impl Effect for Echo {
    /// The press is the first colour, the last echo the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let echoes = self.echoes;
        let life = echoes as f32 * self.hop + FADE;
        self.calls.take(ctx);
        self.calls
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < life));
        self.canvas.begin(ctx);
        let hue = |i: i64| gradient::open(&self.colors, i as f32 / echoes as f32);
        for call in self.calls.iter() {
            let n = call.times(ctx.t, self.speed);
            let glow = n.gone.map_or(1.0, |g| (1.0 - g / 0.35).max(0.0));
            self.canvas.dot(call.pos, 1.0, 0.95 * glow, hue(0));
            let last = (n.held / AGAIN) as i64;
            let first = ((n.age - life) / AGAIN).ceil().max(0.0) as i64;
            for k in first..=last {
                for i in 0..=echoes {
                    let age = n.age - k as f32 * AGAIN - i as f32 * self.hop;
                    if !(0.0..FADE).contains(&age) {
                        continue;
                    }
                    let left = 1.0 - age / FADE;
                    let rise = (0.6 + age / 0.05).min(1.0);
                    let level = 0.95 * WEAKER.powi(i as i32) * left * left * rise;
                    let radius =
                        self.radius * self.smaller.powi(i as i32) * (0.35 + 0.65 * call.room);
                    let at = answer(call.pos, (i, echoes), ctx.size);
                    let mirrored = [ctx.size[0] - at[0], ctx.size[1] - at[1]];
                    for at in [Some(at), (i > 0).then_some(mirrored)]
                        .into_iter()
                        .flatten()
                    {
                        // The halo is a step ahead in colour: a pale one at a low level is grey.
                        self.canvas.dot(at, radius, 0.8 * level, hue(i + 2));
                        self.canvas.dot(at, 0.98, level, hue(i));
                    }
                }
            }
        }
        self.canvas.show(out);
        self.calls.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echoes_start_at_the_key_and_always_have_a_way_to_go() {
        for (x, end) in [(0.5, 7.0), (6.5, 0.5), (7.5, 14.5), (14.0, 8.0)] {
            let at = |i| answer([x, 0.5], (i, 5), [15.0, 5.0]);
            assert_eq!(at(0), [x, 0.5]);
            assert_eq!(at(5), [end, 0.5]);
        }
    }
}
