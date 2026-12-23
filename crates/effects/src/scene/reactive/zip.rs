//! Reactive: a zip in the row of the key. Two sliders run off to both sides and the lining shows between them, a
//! long lens that is widest at the key. Held, it stays open; let go, the sliders come back and meet on the key.

use led_core::{Rgb, dial::zip};

use super::super::{
    paint::{Nearest, over},
    space::positions,
    tone::{dim, smoothstep},
    touches::{Times, Touches},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Keys a second a slider runs.
const RUN: f32 = 25.0;
/// Seconds a tap keeps it open, and how far a lone tap opens it to each side. In fast typing it is less, or all rows
/// would stand open.
const TAPPED: f32 = 0.3;
const TAP: f32 = 8.0;
/// Seconds the key glints after the sliders met.
const GLINT: f32 = 0.25;
/// Key units the row beside opens to each side.
const LENS: f32 = 3.0;
/// The light of a lining that has the colour of the sliders: they must stand out.
const PLAIN: f32 = 0.5;
/// More than this many presses at once drop the oldest.
const MAX_ZIPS: usize = 32;

pub(crate) struct Zip {
    colors: Vec<Rgb>,
    speed: f32,
    /// Key units to each side.
    reach: f32,
    /// Seconds of scene time.
    close: f32,
    /// Rows above and below that open too.
    beside: f32,
    slider: f32,
    zips: Touches,
}

impl Zip {
    pub(crate) fn new(p: Params) -> Self {
        Self {
            reach: p.dials.get(&zip::REACH),
            close: p.dials.get(&zip::CLOSE) * p.speed,
            beside: (p.dials.get(&zip::HEIGHT) - 1.0) / 2.0,
            slider: p.dials.part(&zip::SLIDER),
            colors: p.colors,
            speed: p.speed,
            zips: Touches::new(MAX_ZIPS),
        }
    }
}

/// Key units a zip with this much `room` wants to open to each side, and the part of that still open.
fn opening(n: Times, room: f32, reach: f32, close: f32) -> (f32, f32) {
    let tap = (TAP * room * room * room).clamp(1.5, reach);
    // Held, it has the whole row, whatever was typed around it.
    let wants = tap + (reach - tap) * smoothstep(0.2, 0.45, n.held);
    let open = n.held.max(TAPPED);
    let shut = ((n.age - open) / close).clamp(0.0, 1.0);
    (
        (RUN * n.age.min(open)).min(wants),
        1.0 - smoothstep(0.0, 1.0, shut),
    )
}

impl Effect for Zip {
    /// The last colour is the sliders'; the linings take the others in turn.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.zips.take(ctx);
        let life = self.close + GLINT;
        self.zips
            .retain(ctx.t, self.speed, |n| n.age < n.held.max(TAPPED) + life);
        let last = self.colors.len().saturating_sub(1);
        let metal = self.colors.get(last).copied().unwrap_or_default();
        for zip in self.zips.iter() {
            let n = zip.times(ctx.t, self.speed);
            let (full, open) = opening(n, zip.room, self.reach, self.close);
            let lining = match last {
                0 => dim(metal, PLAIN),
                _ => self.colors[zip.order as usize % last],
            };
            // The sliders stop at the ends of the row, and both start back from there at the same time.
            let [x0, y0] = zip.pos;
            let mut ends = [0.0f32; 2];
            for [x, y] in positions(ctx) {
                if (y - y0).abs() < 0.5 {
                    ends = [ends[0].max(x0 - x), ends[1].max(x - x0)];
                }
            }
            let tips = ends.map(|end| full.min(end) * open);
            let sliders = [x0 - tips[0], x0 + tips[1]];
            let near = sliders.map(|x| Nearest::to(ctx, |_| x));
            let glint = ((n.age - n.held.max(TAPPED) - self.close) / GLINT).clamp(0.0, 1.0);
            for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                let (dx, dy) = (x - x0, (y - y0).abs());
                let tip = tips[usize::from(dx >= 0.0)];
                let inside = tip - dx.abs();
                if dy < 0.5 {
                    if open > 0.0 {
                        over(px, lining, inside / 0.8 + 0.5);
                    }
                    let slider = (0..2)
                        .map(|i| near[i].line(y, (x - sliders[i]).abs()))
                        .fold(0.0, f32::max);
                    over(px, metal, slider * self.slider * (1.0 - glint));
                    // Without a slider the key itself still answers, and lets go softly.
                    if dx == 0.0 {
                        over(px, lining, (1.0 - self.slider) * (1.0 - glint));
                    }
                } else {
                    // 1 in the outermost row that opens, more in the ones between.
                    let deep = 1.0 + self.beside - dy;
                    let wide = (LENS * deep).min(tip);
                    if deep > 0.0 && wide > dx.abs() {
                        let light = (0.55 * deep).min(0.85) * (1.0 - 0.6 * dx.abs() / wide);
                        over(px, dim(lining, light), (wide - dx.abs()) / 0.8);
                    }
                }
            }
        }
        self.zips.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(age: f32, held: f32) -> Times {
        let gone = (age > held).then_some(age - held);
        Times { age, held, gone }
    }

    #[test]
    fn a_held_zip_opens_all_the_way_and_closes_after_the_key() {
        let wide = |n: Times, room: f32| {
            let (full, open) = opening(n, room, 15.0, 0.7);
            full * open
        };
        assert_eq!(wide(at(0.0, 0.0), 1.0), 0.0);
        assert!(wide(at(2.0, 2.0), 1.0) > 14.9);
        assert!(wide(at(2.0, 2.0), 0.4) > 14.9, "held, it needs no room");
        assert!((wide(at(2.35, 2.0), 1.0) - 7.5).abs() < 0.1);
        assert!(wide(at(2.71, 2.0), 1.0) < 0.001);
        // A tap opens it far enough to be seen, less among many.
        assert!(wide(at(0.3, 0.05), 1.0) > 7.0);
        assert!(wide(at(0.3, 0.05), 0.5) < 2.0);
    }
}
