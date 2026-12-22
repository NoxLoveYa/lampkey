//! Reactive: an arc jumps from the last key to this one, forks on the way and leaves a faint path. Held, it
//! stands between them and writhes.

use led_core::{Direction, Rgb};

use super::super::{
    canvas::Canvas,
    noise::noise,
    space::{distance, mix},
    tone::gradient,
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Rgba};

/// Seconds at speed 1.0: the path stays this long, and the second, weaker stroke comes this late.
const PATH: f32 = 1.3;
const SECOND: f32 = 0.16;
/// Key units between two bends, and how far a bend goes off the straight line.
const BEND: f32 = 1.5;
const AMP: f32 = 1.35;
const MAX_BENDS: usize = 16;
/// More than this many arcs at once drop the oldest.
const MAX_ARCS: usize = 12;

pub(crate) struct Lightning {
    colors: Vec<Rgb>,
    speed: f32,
    arcs: Touches,
    canvas: Canvas,
}

impl Lightning {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            arcs: Touches::new(MAX_ARCS),
            canvas: Canvas::new(),
        }
    }
}

/// The bends of a jagged line from `a` to `b`, both ends included. `shape` picks one, and a slow change of it
/// makes the line writhe.
fn jagged(a: [f32; 2], b: [f32; 2], seed: f64, shape: f64) -> impl Iterator<Item = [f32; 2]> {
    let len = distance(a, b);
    let n = ((len / BEND).ceil() as usize).clamp(1, MAX_BENDS);
    let across = [-(b[1] - a[1]) / len.max(0.1), (b[0] - a[0]) / len.max(0.1)];
    (0..=n).map(move |i| {
        let on = mix(a, b, i as f32 / n as f32);
        if i == 0 || i == n {
            return on;
        }
        // Left and right in turn, so a bend is a bend.
        let side = if i % 2 == 0 { 0.35 } else { -0.35 };
        let off = AMP * (side + 1.3 * (noise(i as f64 * 7.3 + seed, 0.5, shape) - 0.5));
        [on[0] + across[0] * off, on[1] + across[1] * off]
    })
}

/// How bright a stroke is `age` seconds after it hit: up within a few frames, so that it never snaps, and gone
/// fast.
fn stroke(age: f32) -> f32 {
    if age < 0.0 {
        return 0.0;
    }
    (0.55 + age / 0.09).min(1.0) * (-(age - 0.05).max(0.0) / 0.1).exp()
}

impl Effect for Lightning {
    /// The stroke is the first colour, the path it leaves the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.arcs.take(ctx);
        self.arcs
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < PATH));
        self.canvas.begin(ctx);
        let hue = |p: f32| gradient::open(&self.colors, p);
        for arc in self.arcs.iter() {
            let n = arc.times(ctx.t, self.speed);
            let seed = f64::from(arc.random(0)) * 500.0;
            // With no last key, or the same one again, it comes out of the sky.
            let from = match arc.from {
                Some(from) if from != arc.pos => from,
                _ => [arc.pos[0] + (arc.random(1) - 0.5) * 7.0, -0.6],
            };
            let main = stroke(n.age).max(0.55 * arc.room * stroke(n.age - SECOND));
            let held = n.gone.map_or(1.0, |g| (1.0 - g / 0.2).max(0.0));
            let level = main.max(0.6 * held * (n.held / 0.35).min(1.0));
            // It writhes while it is held; the second stroke of a tap takes its own way.
            let second = n.age > SECOND && n.held < 0.35;
            let shape = f64::from(n.held) * 2.6 + if second { 0.35 } else { 0.0 };
            let left = (1.0 - n.gone.unwrap_or(0.0) / PATH).max(0.0);
            let path = 0.34 * left * left;
            let fork = 1 + (arc.random(2) * 2.9) as usize;
            let mut last = from;
            for (i, bend) in jagged(from, arc.pos, seed, shape).enumerate().skip(1) {
                // It cools as it dies: a pale colour at a low level is grey.
                self.canvas
                    .wire(last, bend, [level, level], hue(0.7 * (1.0 - level)));
                self.canvas.wire(last, bend, [path, path], hue(1.0));
                if i % 3 == fork % 3 && bend != arc.pos {
                    // A branch: two short pieces, away from the line, dimmer.
                    let up = if arc.random(20 + i as i64) < 0.5 {
                        -1.0
                    } else {
                        1.0
                    };
                    let along = (arc.pos[0] - from[0]).signum();
                    let knee = [bend[0] + along * 0.9, bend[1] + up * 0.9];
                    let end = [knee[0] + along * 1.3, knee[1] + up * 0.5];
                    let dim = level * 0.6;
                    self.canvas.wire(bend, knee, [dim, dim], hue(0.5));
                    self.canvas.wire(knee, end, [dim, 0.1 * dim], hue(0.7));
                }
                last = bend;
            }
            // The key itself: struck, then glowing out.
            let glow = n.gone.map_or(1.0, |g| (1.0 - g / 0.5).max(0.0));
            let hit = (-n.age / 0.09).exp();
            self.canvas
                .dot(arc.pos, 1.0, 0.95 * glow * glow, hue(0.8 * (1.0 - glow)));
            self.canvas.dot(arc.pos, 1.8, 0.55 * hit, hue(0.5));
        }
        self.canvas.show(out);
        self.arcs.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
