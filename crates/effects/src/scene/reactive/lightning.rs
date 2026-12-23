//! Reactive: an arc jumps from the last key to this one, forks on the way and leaves a glowing path. Held, it
//! stands between them and writhes.

use led_core::{Rgb, dial::lightning};

use super::super::{
    canvas::Canvas,
    noise::noise,
    space::{distance, mix},
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0 after the release: the path holds its light until the first, and is gone at the second.
const PATH: [f32; 2] = [0.5, 1.2];
/// Its light, of the stroke's.
const AFTER: f32 = 0.34;
/// The second, weaker stroke comes this late, and the key glows this long.
const SECOND: f32 = 0.16;
const GLOW: f32 = 0.5;
/// How far a lone arc shines on the keys beside it, key units, and with how much of its light.
const HALO: f32 = 1.75;
const HALO_LIGHT: f32 = 0.6;
/// Key units a fork is long, and at most this much of its arc.
const FORK: f32 = 2.7;
const FORK_MOST: f32 = 0.6;
/// The light of its path, of the arc's.
const FORK_AFTER: f32 = 0.7;
/// Key units between two bends, and how far a bend goes off the straight line.
const BEND: f32 = 1.5;
const AMP: f32 = 1.35;
const MAX_BENDS: usize = 16;
/// More than this many arcs at once drop the oldest.
const MAX_ARCS: usize = 12;

pub(crate) struct Lightning {
    colors: Vec<Rgb>,
    speed: f32,
    /// How far a bend goes off the straight line, key units.
    amp: f32,
    /// Length of the forks, of the usual.
    fork: f32,
    /// Whether a second stroke follows.
    twice: bool,
    /// How long the path stays, of the usual.
    stay: f32,
    arcs: Touches,
    canvas: Canvas,
}

impl Lightning {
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
            amp: AMP * dials.part(&lightning::JAG),
            fork: dials.part(&lightning::FORK),
            twice: dials.get(&lightning::SECOND) == 0.0,
            stay: dials.part(&lightning::STAY),
            arcs: Touches::new(MAX_ARCS),
            canvas: Canvas::new(),
        }
    }
}

/// The bends of a jagged line from `a` to `b`, both ends included. `shape` picks one, and a slow change of it
/// makes the line writhe; `amp` is how far it bends.
fn jagged(
    [a, b]: [[f32; 2]; 2],
    amp: f32,
    seed: f64,
    shape: f64,
) -> impl Iterator<Item = [f32; 2]> {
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
        let off = amp * (side + 1.3 * (noise(i as f64 * 7.3 + seed, 0.5, shape) - 0.5));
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
        let life = (PATH[1] * self.stay).max(GLOW);
        self.arcs
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < life));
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
            let again = if self.twice {
                0.55 * arc.room * stroke(n.age - SECOND)
            } else {
                0.0
            };
            let main = stroke(n.age).max(again);
            let held = n.gone.map_or(1.0, |g| (1.0 - g / 0.2).max(0.0));
            let level = main.max(0.6 * held * (n.held / 0.35).min(1.0));
            // It writhes while it is held; the second stroke of a tap takes its own way.
            let second = self.twice && n.age > SECOND && n.held < 0.35;
            let shape = f64::from(n.held) * 2.6 + if second { 0.35 } else { 0.0 };
            // In fast typing the paths go sooner, or they would fill the board.
            let [hold, end] = PATH.map(|s| (s * self.stay * arc.room * arc.room).max(0.01));
            let path = AFTER * smoothstep(end, hold, n.gone.unwrap_or(0.0));
            let halo = HALO_LIGHT * arc.room * arc.room * path.max(0.5 * level);
            // One of the bends between the ends, and every third after it.
            let fork =
                1 + (arc.random(2) * (distance(from, arc.pos) / BEND).clamp(1.0, 2.9)) as usize;
            // Never longer than its arc, so the way to the key stays the main one.
            let most = FORK_MOST * self.fork * distance(from, arc.pos) / FORK;
            let long = self.fork.min(most);
            let mut last = from;
            for (i, bend) in jagged([from, arc.pos], self.amp, seed, shape)
                .enumerate()
                .skip(1)
            {
                // It cools as it dies: a pale colour at a low level is grey.
                self.canvas
                    .wire(last, bend, [level, level], hue(0.7 * (1.0 - level)));
                self.canvas.wire(last, bend, [path, path], hue(1.0));
                self.canvas.streak(last, bend, HALO, [halo, halo], hue(1.0));
                if i % 3 == fork % 3 && bend != arc.pos && long > 0.0 {
                    // A branch: two short pieces, away from the line, dimmer.
                    let up = if arc.random(20 + i as i64) < 0.5 {
                        -1.0
                    } else {
                        1.0
                    };
                    let along = (arc.pos[0] - from[0]).signum();
                    let knee = [bend[0] + along * 0.9 * long, bend[1] + up * 0.9 * long];
                    let end = [knee[0] + along * 1.3 * long, knee[1] + up * 0.5 * long];
                    let dim = level * 0.6;
                    self.canvas.wire(bend, knee, [dim, dim], hue(0.5));
                    self.canvas.wire(knee, end, [dim, 0.1 * dim], hue(0.7));
                    let after = path * FORK_AFTER;
                    self.canvas.wire(bend, knee, [after, after], hue(1.0));
                    self.canvas.wire(knee, end, [after, 0.4 * after], hue(1.0));
                }
                last = bend;
            }
            // The key itself: struck, then glowing out.
            let glow = n.gone.map_or(1.0, |g| (1.0 - g / GLOW).max(0.0));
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
