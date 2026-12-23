//! Beams of light stand on the bottom edge, lean over the board like slow wipers and cross.

use std::{array, f32::consts::PI};

use led_core::{Rgb, dial::searchlights};

use super::super::{
    laps::mix,
    lights::{cycle, pick},
    space::{positions, time},
    tone::smoothstep,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

const MOST: usize = 3;
/// Seconds of each beam to swing there and back, and where in its swing it starts. They never meet at the same place
/// twice in a row.
const SWING: [f32; MOST] = [7.0, 9.0, 11.0];
const START: [f64; MOST] = [0.2, 0.62, 0.4];
/// The widest lean from upright, in degrees. A beam at the side leans outward by only a part of it.
const LEAN: f32 = 50.0;
const OUTWARD: f32 = 0.2;
/// Half the width at the foot, and how much light is left at the top.
const FOOT: f32 = 0.5;
const TOP_LIGHT: f32 = 0.55;

pub(crate) struct Searchlights {
    colors: Vec<Rgb>,
    speed: f32,
    beams: usize,
    /// Half the width at the top row.
    half: f32,
    /// Radians.
    widest: f32,
    /// A wide swing takes longer, so that no key is passed too often.
    slower: f32,
    /// Scene seconds.
    pause: f32,
}

/// One beam now: where it stands, the way it points and its colour.
struct Beam {
    foot: f32,
    sin: f32,
    cos: f32,
    color: [f32; 3],
}

impl Searchlights {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let lean = dials.part(&searchlights::LEAN);
        Self {
            colors,
            speed,
            beams: dials.get(&searchlights::BEAMS) as usize,
            half: dials.get(&searchlights::WIDTH) / 2.0,
            widest: (LEAN * lean).to_radians(),
            slower: lean.max(1.0).powi(2),
            pause: dials.get(&searchlights::PAUSE) * speed,
        }
    }

    fn beam(&self, i: usize, t: f64, width: f32) -> Beam {
        let swing = SWING[i] * self.slower;
        let period = swing + 2.0 * self.pause;
        let (n, f) = cycle(t / f64::from(period) + START[i]);
        let over = sway(f * period, swing, self.pause);
        // One beam stands in the middle and leans to both sides, two lean toward each other, the third is in between.
        let (foot, lean) = match i {
            0 if self.beams > 1 => (0.15, mix([-OUTWARD, 1.0], over)),
            1 => (0.85, -mix([-OUTWARD, 1.0], over)),
            _ => (0.5, mix([-1.0, 1.0], over)),
        };
        let (sin, cos) = (lean * self.widest).sin_cos();
        Beam {
            foot: foot * width,
            sin,
            cos,
            color: self.color(i, n, f),
        }
    }

    /// With more colours than beams, a beam goes on to its next colour at the end of each swing.
    fn color(&self, i: usize, n: i64, f: f32) -> [f32; 3] {
        let len = self.colors.len().max(1);
        let turn = if len > self.beams { self.beams } else { 0 };
        let at = |n: i64| {
            let c = (i as i64 + n * turn as i64).rem_euclid(len as i64);
            let c = pick(&self.colors, (c as f32 + 0.5) / len as f32);
            [c.r, c.g, c.b].map(f32::from)
        };
        let (now, next) = (at(n), at(n + 1));
        array::from_fn(|c| mix([now[c], next[c]], smoothstep(0.85, 1.0, f)))
    }
}

/// Where a beam is between its two ends, `0.0..=1.0`, `at` seconds into its period: over, a pause, back, a pause.
fn sway(at: f32, swing: f32, pause: f32) -> f32 {
    let half = swing / 2.0 + pause;
    let go = (at % half / (swing / 2.0)).min(1.0);
    let there = 0.5 - 0.5 * (PI * go).cos();
    if at < half { there } else { 1.0 - there }
}

impl Effect for Searchlights {
    /// Beam by beam the next colour. Where beams cross, their light adds up.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let beams: [Beam; MOST] = array::from_fn(|i| self.beam(i, t, w));
        let top = (h - 0.5).max(1.0);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let up = h - y;
            let high = (up / top).clamp(0.0, 1.0);
            let half = mix([FOOT, self.half], high);
            let mut sum = [0.0_f32; 3];
            for beam in &beams[..self.beams.min(MOST)] {
                let dx = x - beam.foot;
                if dx * beam.sin + up * beam.cos <= 0.0 {
                    continue;
                }
                let beside = (dx * beam.cos - up * beam.sin).abs();
                let light =
                    smoothstep(half + 0.3, half - 0.3, beside) * mix([1.0, TOP_LIGHT], high);
                for (sum, c) in sum.iter_mut().zip(beam.color) {
                    *sum += c * light;
                }
            }
            // The colour at full light, and how much of it as coverage. Two beams together are whiter, not cut off.
            let most = sum.iter().copied().fold(0.0, f32::max);
            *px = if most < 1.0 {
                Rgba::CLEAR
            } else {
                let [r, g, b] = sum.map(|c| (c * 255.0 / most).round() as u8);
                Rgba::new(Rgb::new(r, g, b), most.round() as u8)
            };
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beam_rests_at_both_ends_and_never_jumps() {
        let (swing, pause) = (7.0, 0.4);
        for (at, place) in [(0.0, 0.0), (3.6, 1.0), (3.85, 1.0), (7.5, 0.0), (7.75, 0.0)] {
            assert!((sway(at, swing, pause) - place).abs() < 1e-4, "{at}");
        }
        for pause in [0.0, 0.4, 8.0] {
            let period = swing + 2.0 * pause;
            let mut last = sway(0.0, swing, pause);
            for i in 1..=2000 {
                let at = period * 0.9999 * i as f32 / 2000.0;
                let now = sway(at, swing, pause);
                assert!((now - last).abs() < 0.01, "a jump at {at}, pause {pause}");
                last = now;
            }
        }
    }
}
