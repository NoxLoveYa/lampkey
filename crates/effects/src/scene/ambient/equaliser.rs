//! Columns jump to a beat of their own (no sound is read). A cap hangs above each and falls after it.

use led_core::{Rgb, dial::equaliser};

use super::super::{
    laps::mix,
    noise::hash,
    space::{positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

const MOST: usize = 6;
/// The narrowest a column gets with the gap beside it, in key units: a small board has fewer.
const PITCH: f32 = 2.4;
/// The most jumps a second of one column. A jump and the cap falling after it pass a key twice.
const JUMPS: f32 = 0.96;
/// Beats of one phrase. The last one is a rest, while a column still jumps every few beats.
const PHRASE: i64 = 8;
/// How high a column stands at rest, as a part of the board.
const LOW: f32 = 0.2;
/// Real seconds the cap hangs, and then takes to fall.
const HANG: f32 = 0.4;
const DROP: f32 = 0.45;

pub(crate) struct Equaliser {
    colors: Vec<Rgb>,
    speed: f32,
    /// A minute, at speed 1.
    beat: f32,
    columns: usize,
    /// A column jumps on every so many beats, its neighbour one beat before it.
    skip: i64,
    /// Real seconds.
    rise: f32,
    sink: f32,
    cap: bool,
    mirror: bool,
}

impl Equaliser {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let beat = dials.get(&equaliser::BEAT);
        let hard = dials.part(&equaliser::BOUNCE);
        let brisk = speed.clamp(0.5, 1.5);
        Self {
            colors,
            speed,
            beat,
            columns: dials.get(&equaliser::COLUMNS) as usize,
            skip: ((beat * speed / 60.0 / JUMPS - 1e-4).ceil() as i64).max(1),
            rise: mix([0.24, 0.04], hard) / brisk,
            sink: mix([1.2, 0.5], hard) / brisk,
            cap: dials.get(&equaliser::CAP) == 0.0,
            mirror: dials.get(&equaliser::MIRROR) == 1.0,
        }
    }

    /// Column `i` jumps on beat `k`.
    fn jumps(&self, k: i64, i: i64) -> bool {
        let rest = self.skip < 4 && k.rem_euclid(PHRASE) == PHRASE - 1;
        (k + i).rem_euclid(self.skip) == 0 && !rest
    }

    /// How high column `i` stands and how high its cap hangs, as parts of the board. `side` is 0 for the low notes on
    /// the left, which jump on the beat, and 1 for the high ones, which jump between.
    fn heights(&self, t: f64, i: i64, side: f32) -> [f32; 2] {
        let beats = t * f64::from(self.beat) / 60.0 - if side > 0.6 { 0.5 } else { 0.0 };
        let now = beats.floor() as i64;
        let (mut tall, mut top) = (LOW, LOW);
        for k in now - 3 * self.skip..=now {
            let in_phrase = k.rem_euclid(PHRASE);
            if !self.jumps(k, i) {
                continue;
            }
            let age = (beats - k as f64) as f32 * 60.0 / (self.beat * self.speed);
            // A phrase starts with a jump to the top.
            let peak = if in_phrase < self.skip {
                1.0
            } else {
                mix([0.42, 0.92], hash(k, i, 3)) - 0.12 * side
            };
            let up = peak * smoothstep(0.0, self.rise, age);
            let sunk = (age - self.rise).max(0.0) / self.sink;
            tall = tall.max(up * (1.0 - sunk * sunk));
            let fallen = (age - self.rise - HANG).max(0.0) / DROP;
            top = top.max(up * (1.0 - fallen * fallen));
        }
        [tall, top.max(tall)]
    }
}

impl Effect for Equaliser {
    /// The first colour is the cap, the rest the columns from the top down.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let n = self.columns.min((w / PITCH) as usize).clamp(1, MOST);
        let pitch = w / n as f32;
        // One clear key between two columns.
        let half = ((pitch - 1.0) / 2.0).max(0.5);
        let mut heights = [[0.0; 2]; MOST];
        for (i, height) in heights[..n].iter_mut().enumerate() {
            let side = if n > 1 {
                i as f32 / (n - 1) as f32
            } else {
                0.0
            };
            *height = if self.mirror {
                self.heights(t, i.min(n - 1 - i) as i64, (2.0 * side - 1.0).abs())
            } else {
                self.heights(t, i as i64, side)
            };
        }
        let body: &[Rgb] = match self.colors.split_first() {
            Some((_, rest)) if self.cap && !rest.is_empty() => rest,
            _ => &self.colors,
        };
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let i = ((x / pitch) as usize).min(n - 1);
            let beside = x - (i as f32 + 0.5) * pitch;
            if !(-half..half).contains(&beside) {
                *px = Rgba::CLEAR;
                continue;
            }
            let [tall, top] = heights[i];
            // The middle of the key above the bottom edge.
            let up = h - y;
            let fill = smoothstep(-0.15, 0.35, tall * h - up);
            let cap = if self.cap {
                smoothstep(0.7, 0.4, (up - (top * h + 0.5).min(h - 0.5)).abs())
            } else {
                0.0
            };
            let (color, level) = if cap > fill.min(0.5) {
                (gradient::open(&self.colors, 0.0), cap)
            } else {
                let level = fill * mix([0.75, 1.0], up / h);
                (gradient::open(body, 1.0 - up / h), level)
            };
            *px = match alpha(level) {
                0 => Rgba::CLEAR,
                a => Rgba::new(color, a),
            };
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use led_core::{Dials, Direction, EffectKind, Scene};

    use super::*;

    /// However fast the beat, a column jumps at most once a second, and every column does jump.
    #[test]
    fn no_column_jumps_more_than_once_a_second() {
        let all = EffectKind::Scene(Scene::Equaliser).dials();
        for beat in [50.0, 100.0, 110.0, 140.0] {
            for speed in [0.5, 1.0, 1.7, 4.0] {
                let mut dials = Dials::default();
                dials.set(all, equaliser::BEAT.id, beat);
                let scene = Equaliser::new(Params {
                    colors: vec![Rgb::WHITE],
                    speed,
                    direction: Direction::Right,
                    dials,
                });
                for i in 0..MOST as i64 {
                    let jumps: Vec<i64> = (0..160).filter(|&k| scene.jumps(k, i)).collect();
                    let what = format!("column {i}, beat {beat}, speed {speed}");
                    assert!(jumps.len() > 2, "{what} stands still");
                    let second = beat * speed / 60.0;
                    let close = jumps.windows(2).find(|j| ((j[1] - j[0]) as f32) < second);
                    assert!(close.is_none(), "{what}: {close:?}");
                }
            }
        }
    }
}
