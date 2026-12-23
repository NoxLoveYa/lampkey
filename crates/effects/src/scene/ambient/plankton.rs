//! Dark water. Something unseen darts through it and leaves a glowing wake.

use std::ops::Range;

use led_core::{Rgb, dial::plankton};

use super::super::{
    laps::mix,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys per swimmer, and the most swimmers as it comes.
const AREA: f32 = 30.0;
const MAX_SWIMMERS: f32 = 5.0;
/// How often a second a swimmer picks a new place. It darts there, slows down and turns. Darting more often
/// sweeps a key too many times a second.
const TURNS: f64 = 0.33;
/// The wake: how many points of the past way it has, and seconds between them.
const POINTS: usize = 20;
const GAP: f64 = 0.11;
/// Radius of the wake, fresh and old, in key units.
const WIDTH: [f32; 2] = [0.75, 1.7];
/// Key units per second that wake the water fully.
const FAST: f32 = 3.0;
/// Seconds in which a key follows the light once a setting is changed: a longer or thinner wake would flash more often
/// than the WCAG limit allows.
const EASE: f32 = 0.15;
/// How often a second a speck of the glow brightens, at any speed: faster would flicker.
const TWINKLE: f64 = 0.9;

pub(crate) struct Plankton {
    colors: Vec<Rgb>,
    speed: f32,
    /// How many swimmers, of the usual.
    count: f32,
    /// Seconds between two points of a wake, and its radius, fresh and old.
    gap: f64,
    width: [f32; 2],
    /// Whether keys follow slowly, and the light and age each has reached.
    eased: bool,
    seen: Vec<[f32; 2]>,
    wake: Vec<Glow>,
    /// Each swimmer's lit pieces in `wake`, and the box that holds all their light.
    swimmers: Vec<(Range<usize>, [[f32; 2]; 2])>,
}

/// A piece of a wake: its newer end, the way to its older end, how strongly it was stirred, its age from 0
/// (now) to 1 (dark), and the box that holds its light.
struct Glow {
    low: [f32; 2],
    high: [f32; 2],
    pos: [f32; 2],
    way: [f32; 2],
    light: f32,
    age: f32,
}

impl Plankton {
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
            count: dials.part(&plankton::COUNT),
            gap: GAP * f64::from(dials.part(&plankton::WAKE)),
            width: WIDTH.map(|r| r * dials.part(&plankton::WIDTH)),
            eased: !dials.is_empty(),
            seen: Vec::new(),
            wake: Vec::new(),
            swimmers: Vec::new(),
        }
    }
}

/// Where swimmer `i` is at `t`. Noise eases in and out of every place, so it darts and rests.
fn swim(i: usize, t: f64, size: [f32; 2]) -> [f32; 2] {
    let at = t * TURNS + i as f64 * 0.37;
    [0, 1].map(|axis: usize| {
        let v = noise(i as f64 * 5.0, axis as f64 * 3.0, at);
        ((v - 0.5) * 1.35 + 0.5) * size[axis]
    })
}

impl Effect for Plankton {
    /// Fresh glow is the first colour, old glow the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let twinkle = time(ctx, 1.0) * TWINKLE;
        let [w, h] = ctx.size;
        let swimmers = (w * h / AREA).min(MAX_SWIMMERS) * self.count;
        let swimmers = (swimmers.round() as usize).max(1);
        self.wake.clear();
        self.swimmers.clear();
        let reach = self.width[0].max(self.width[1]);
        for i in 0..swimmers {
            let mut pos = swim(i, t, ctx.size);
            let from = self.wake.len();
            let mut lit = [[f32::MAX; 2], [f32::MIN; 2]];
            for p in 0..POINTS {
                let older = swim(i, t - (p + 1) as f64 * self.gap, ctx.size);
                let way = [older[0] - pos[0], older[1] - pos[1]];
                let light = smoothstep(0.1, FAST, way[0].hypot(way[1]) / self.gap as f32);
                // Water that was not stirred stays dark: no key has to look at it.
                if light > 0.0 {
                    let low = [0, 1].map(|axis| pos[axis].min(older[axis]) - reach);
                    let high = [0, 1].map(|axis| pos[axis].max(older[axis]) + reach);
                    for axis in 0..2 {
                        lit[0][axis] = lit[0][axis].min(low[axis]);
                        lit[1][axis] = lit[1][axis].max(high[axis]);
                    }
                    let age = p as f32 / POINTS as f32;
                    self.wake.push(Glow {
                        low,
                        high,
                        pos,
                        way,
                        light,
                        age,
                    });
                }
                pos = older;
            }
            self.swimmers.push((from..self.wake.len(), lit));
        }
        // The first picture is there at once.
        let follow = if self.seen.len() == out.len() {
            1.0 - (-ctx.dt.as_secs_f32() / EASE).exp()
        } else {
            1.0
        };
        self.seen.resize(out.len(), [0.0; 2]);
        for (i, (px, [x, y])) in out.iter_mut().zip(positions(ctx)).enumerate() {
            let (mut level, mut at) = (0.0, 0.0);
            let near = self.swimmers.iter().filter(|(_, [low, high])| {
                x >= low[0] && x <= high[0] && y >= low[1] && y <= high[1]
            });
            let pieces = near.flat_map(|(pieces, _)| &self.wake[pieces.clone()]);
            for glow in pieces
                .filter(|g| x >= g.low[0] && x <= g.high[0] && y >= g.low[1] && y <= g.high[1])
            {
                let [dx, dy] = [x - glow.pos[0], y - glow.pos[1]];
                let [wx, wy] = glow.way;
                // The nearest place on the piece, so a fast wake is a line and not a row of dots.
                let along = ((dx * wx + dy * wy) / (wx * wx + wy * wy).max(1e-6)).clamp(0.0, 1.0);
                let age = glow.age + along / POINTS as f32;
                let width = mix(self.width, age);
                let d2 = ((dx - along * wx).powi(2) + (dy - along * wy).powi(2)) / (width * width);
                if d2 < 1.0 {
                    let light = glow.light * (1.0 - d2) * (1.0 - age).max(0.0).powf(1.3);
                    if light > level {
                        (level, at) = (light, age);
                    }
                }
            }
            if level > 0.0 {
                // Each key is its own speck, and twinkles as the glow dies.
                let speck = noise(f64::from(hash(i as i64, 0, 0)) * 900.0, 0.0, twinkle);
                level *= 1.0 - (0.2 + 0.6 * at) * (1.0 - smoothstep(0.2, 0.75, speck));
            }
            let mut light = smoothstep(0.02, 0.75, level);
            if self.eased {
                let seen = &mut self.seen[i];
                // A key that the wake has left keeps its colour while it goes out.
                let age = if level > 0.0 { at } else { seen[1] };
                *seen = [mix([seen[0], light], follow), age];
                [light, at] = *seen;
                level = light;
            }
            let a = alpha(light);
            if a > 0 {
                let faint = 0.35 * (1.0 - level);
                *px = Rgba::new(gradient::open(&self.colors, at + faint), a);
            }
        }
        next_frame(ctx.t)
    }
}
