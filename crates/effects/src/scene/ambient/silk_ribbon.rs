//! One ribbon lies across the board and waves. Where it twists it is thin and shows its back.

use std::f32::consts::{PI, TAU};

use led_core::{Rgb, dial::silk_ribbon};

use super::super::{
    laps::turn,
    lights::{Light, cycle, pair},
    space::{positions, time},
    tone::{dim, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys from crest to crest: the long wave and the short one on top.
const LONG: f32 = 12.5;
const SHORT: f32 = 6.1;
/// Keys a second the waves travel. The short one is slower, so the shape does not repeat soon.
const PACE: f64 = 2.5;
const LAG: f64 = 0.8;
/// The share of the long wave in the swing.
const SWELL: f32 = 0.74;
/// Seconds a twist takes from edge to edge, and how long it is at most, in keys.
const LAP: f64 = 12.0;
const TWIST: f32 = 5.0;
/// As many as the settings offer.
const MAX_TWISTS: usize = silk_ribbon::TWISTS.max as usize;
/// Half the width of a ribbon seen from the side.
const EDGE_ON: f32 = 0.4;

pub(crate) struct SilkRibbon {
    colors: Vec<Rgb>,
    speed: f32,
    thick: f32,
    /// Keys the middle of the ribbon goes up and down.
    swing: f32,
    twists: usize,
    ribbons: usize,
}

/// Where a twist is, and how many twists came before it.
#[derive(Clone, Copy, Default)]
struct Twist {
    at: f32,
    number: i64,
}

impl SilkRibbon {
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
            thick: dials.get(&silk_ribbon::THICK),
            // One row still leaves it a little life.
            swing: 0.3 + 0.4 * (dials.get(&silk_ribbon::SWING) - 1.0),
            twists: dials.get(&silk_ribbon::TWISTS) as usize,
            ribbons: dials.get(&silk_ribbon::RIBBONS) as usize,
        }
    }

    /// Keys a twist is long on a board `w` wide, so that the ribbon lies flat between two.
    fn twist_len(&self, w: f32) -> f32 {
        TWIST.min(0.8 * (w + 4.0) / self.twists.max(1) as f32)
    }

    fn twists(&self, t: f64, ribbon: usize, w: f32) -> [Twist; MAX_TWISTS] {
        let len = self.twist_len(w);
        let mut twists = [Twist::default(); MAX_TWISTS];
        for (i, twist) in twists.iter_mut().take(self.twists).enumerate() {
            let apart = i as f64 / self.twists as f64 + ribbon as f64 * 0.31;
            let (lap, f) = cycle(t / LAP + apart);
            *twist = Twist {
                at: f * (w + len) - len / 2.0,
                number: lap * self.twists as i64 + i as i64,
            };
        }
        twists
    }

    fn front(&self, ribbon: usize) -> Rgb {
        pair(&self.colors, ribbon)[0]
    }

    /// The colours that no front has take turns. With none left it is the front in the shade, so that two ribbons can
    /// be told apart.
    fn back(&self, ribbon: usize, twist: i64) -> Rgb {
        match self.colors.get(self.ribbons..) {
            None | Some([]) => dim(self.front(ribbon), 0.45),
            Some(rest) => rest[(twist + ribbon as i64).rem_euclid(rest.len() as i64) as usize],
        }
    }
}

impl Effect for SilkRibbon {
    /// The front in the first colour, the back in the others. A second ribbon lies behind, in the second colour.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let long = turn(t, PACE / f64::from(LONG));
        let short = turn(t, PACE * LAG / f64::from(SHORT));
        let len = self.twist_len(w);
        let twists = [0, 1].map(|ribbon| self.twists(t, ribbon, w));
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            // What the ribbons in front leave to see.
            let mut open = 1.0;
            for (ribbon, twists) in twists.iter().enumerate().take(self.ribbons) {
                // The second rises where the first falls: a braid.
                let shift = ribbon as f32 * 0.5;
                let a = (x / LONG + shift) * TAU - long;
                let b = (x / SHORT + shift * 1.3 + 0.2) * TAU - short;
                let wave = SWELL * a.sin() + (1.0 - SWELL) * b.sin();
                let slope = SWELL * a.cos() * TAU / LONG + (1.0 - SWELL) * b.cos() * TAU / SHORT;
                // As thick on a slope as on the flat.
                let off = (y - h / 2.0 - self.swing * wave) / 1.0_f32.hypot(self.swing * slope);
                // 1 is the front, -1 the back, 0 its edge.
                let (mut face, mut back) = (1.0_f32, 0);
                for twist in &twists[..self.twists] {
                    let u = (x - twist.at) / (len / 2.0);
                    if u.abs() < 1.0 {
                        face = -(PI * u).cos();
                        back = twist.number;
                    }
                }
                let half = (self.thick / 2.0 * face.abs().sqrt()).max(EDGE_ON);
                let cover = 1.0 - smoothstep(half - 0.15, half + 0.3, off.abs());
                light.brighten(cover * open, || {
                    let up = 0.5 - 0.5 * off / half;
                    let edge = smoothstep(0.3, 0.85, up);
                    // Silk shines in bands that travel with the short wave.
                    let shine = 0.84 + 0.16 * (b + 0.9 + 1.3 * off).sin();
                    if face >= 0.0 {
                        dim(self.front(ribbon), (0.74 + 0.26 * edge) * shine)
                    } else {
                        dim(self.back(ribbon, back), (0.88 + 0.12 * edge) * shine)
                    }
                });
                // A dark gap around the one in front keeps the two apart.
                open *= smoothstep(half + 0.3, half + 1.1, off.abs());
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use led_core::Direction;

    use super::*;

    #[test]
    fn a_back_never_has_the_colour_of_its_front() {
        for n in 1..=16_usize {
            let colors: Vec<Rgb> = (0..n).map(|i| Rgb::new(200, i as u8, 0)).collect();
            let mut ribbon = SilkRibbon::new(Params::new(colors, 1.0, Direction::Right));
            for ribbons in 1..=2 {
                ribbon.ribbons = ribbons;
                for of in 0..ribbons {
                    for twist in -40..40 {
                        let (front, back) = (ribbon.front(of), ribbon.back(of, twist));
                        assert_ne!(front, back, "{n}, {of} of {ribbons}, {twist}");
                    }
                }
            }
        }
    }

    /// A twist comes in and goes out beyond the edges, and keeps its colour on the way.
    #[test]
    fn a_twist_changes_only_out_of_sight() {
        let ribbon = SilkRibbon::new(Params::new(vec![Rgb::WHITE], 1.0, Direction::Right));
        let half = ribbon.twist_len(15.0) / 2.0;
        let mut last = ribbon.twists(0.0, 0, 15.0);
        for i in 1..6000 {
            let now = ribbon.twists(f64::from(i) * 0.01, 0, 15.0);
            for (a, b) in last.iter().zip(&now).take(ribbon.twists) {
                if a.number != b.number {
                    assert!(a.at > 15.0 + half - 0.1 && b.at < 0.1 - half);
                } else {
                    assert!((0.0..0.1).contains(&(b.at - a.at)));
                }
            }
            last = now;
        }
    }
}
