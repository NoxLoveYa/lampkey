//! Reactive: a zip in the row of the key. Two sliders run off to both sides and the lining shows between them, a
//! long lens that is widest at the key. Held, it stays open; let go, the sliders come back and meet on the key. Openings that meet are one.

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

/// One opening as it is now.
struct Gap {
    x: f32,
    y: f32,
    /// Key units to the left and right slider.
    tips: [f32; 2],
    lining: Rgb,
    age: f32,
    /// 1, and down to 0 after the sliders met.
    there: f32,
}

impl Gap {
    /// `x` in the row at `y` is between its sliders.
    fn holds(&self, x: f32, y: f32) -> bool {
        let inside = x > self.x - self.tips[0] + 0.05 && x < self.x + self.tips[1] - 0.05;
        inside && (y - self.y).abs() < 0.5
    }
}

/// Of a zip with this much `room`: the key units it wants to open to each side, the part of that still open, and the
/// light left on the key.
fn opening(n: Times, room: f32, reach: f32, close: f32) -> (f32, f32, f32) {
    let tap = (TAP * room * room).clamp(2.0, reach);
    // Held, it has the whole row and all its time, whatever was typed around it.
    let grown = smoothstep(0.2, 0.45, n.held);
    let wants = tap + (reach - tap) * grown;
    let pace = room * room + (1.0 - room * room) * grown;
    let open = n.held.max(TAPPED);
    let shut = (n.age - open) / (close * pace);
    let glint = (n.age - open - close * pace) / (GLINT * pace);
    (
        (RUN * n.age.min(open)).min(wants),
        1.0 - smoothstep(0.0, 1.0, shut),
        1.0 - glint.clamp(0.0, 1.0),
    )
}

impl Effect for Zip {
    /// The last colour is the sliders'; the linings take the others in turn.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.zips.take(ctx);
        // At most: among many it is gone sooner.
        let life = self.close + GLINT;
        self.zips
            .retain(ctx.t, self.speed, |n| n.age < n.held.max(TAPPED) + life);
        let last = self.colors.len().saturating_sub(1);
        let metal = self.colors.get(last).copied().unwrap_or_default();
        let gaps: Vec<Gap> = (self.zips.iter())
            .map(|zip| {
                let n = zip.times(ctx.t, self.speed);
                let (full, open, there) = opening(n, zip.room, self.reach, self.close);
                // The sliders stop at the ends of the row, and both start back from there at the same time.
                let [x0, y0] = zip.pos;
                let mut ends = [0.0f32; 2];
                for [x, y] in positions(ctx) {
                    if (y - y0).abs() < 0.5 {
                        ends = [ends[0].max(x0 - x), ends[1].max(x - x0)];
                    }
                }
                Gap {
                    x: x0,
                    y: y0,
                    tips: ends.map(|end| full.min(end) * open),
                    lining: match last {
                        0 => dim(metal, PLAIN),
                        _ => self.colors[zip.order as usize % last],
                    },
                    age: n.age,
                    there,
                }
            })
            .collect();
        // First what shows beside the rows, so no row in front is darkened by it.
        for gap in &gaps {
            for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                let (dx, dy) = (x - gap.x, (y - gap.y).abs());
                // 1 in the outermost row that opens, more in the ones between.
                let deep = 1.0 + self.beside - dy;
                let wide = (LENS * deep).min(gap.tips[usize::from(dx >= 0.0)]);
                if dy >= 0.5 && deep > 0.0 && wide > dx.abs() {
                    let light = (0.55 * deep).min(0.85) * (1.0 - 0.6 * dx.abs() / wide);
                    over(px, dim(gap.lining, light), (wide - dx.abs()) / 0.8);
                }
            }
        }
        for gap in &gaps {
            for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                let dx = x - gap.x;
                if (y - gap.y).abs() >= 0.5 {
                    continue;
                }
                let tip = gap.tips[usize::from(dx >= 0.0)];
                if tip > 0.0 {
                    over(px, gap.lining, (tip - dx.abs()) / 0.8 + 0.5);
                }
                // Without a slider the key itself still answers, and lets go softly.
                if dx == 0.0 {
                    over(px, gap.lining, (1.0 - self.slider) * gap.there);
                }
            }
        }
        for (i, gap) in gaps.iter().enumerate() {
            // Two openings that meet are one: only its outer ends have a slider. A new one shows its own first.
            let young = 1.0 - smoothstep(0.06, 0.16, gap.age / self.speed);
            for x0 in [gap.x - gap.tips[0], gap.x + gap.tips[1]] {
                let inside = |(j, other): (usize, &Gap)| j != i && other.holds(x0, gap.y);
                let shown = if gaps.iter().enumerate().any(inside) {
                    young
                } else {
                    1.0
                };
                let near = Nearest::to(ctx, |_| x0);
                for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                    if (y - gap.y).abs() < 0.5 {
                        let line = near.line(y, (x - x0).abs());
                        over(px, metal, line * self.slider * gap.there * shown);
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
            let (full, open, _) = opening(n, room, 15.0, 0.7);
            full * open
        };
        assert_eq!(wide(at(0.0, 0.0), 1.0), 0.0);
        assert!(wide(at(2.0, 2.0), 1.0) > 14.9);
        assert!(wide(at(2.0, 2.0), 0.4) > 14.9, "held, it needs no room");
        assert!((wide(at(2.35, 2.0), 1.0) - 7.5).abs() < 0.1);
        assert!(wide(at(2.71, 2.0), 1.0) < 0.001);
        // A tap opens it far enough to be seen, less among many.
        assert!(wide(at(0.3, 0.05), 1.0) > 7.0);
        assert_eq!(wide(at(0.3, 0.05), 0.5), 2.0);
        assert!(wide(at(0.5, 0.05), 0.5) < 0.001, "and shuts sooner");
    }
}
