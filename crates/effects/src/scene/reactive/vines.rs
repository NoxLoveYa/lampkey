//! Reactive: a vine grows after your typing. It climbs from the edge to the first key, winds on to each next
//! one with leaves on both sides, opens a flower on every key, and withers from its root.

use led_core::{KeyState, Rgb, dial::vines};

use super::{
    super::lights::to_segment,
    super::touches::make_room,
    super::{
        noise::hash,
        space::{distance, events, mix, positions},
        tone::smoothstep,
    },
    glow::{Glow, cover, seconds},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// How fast a stem grows, key units a second, and more for each newer one, so it keeps up with typing.
const GROW: f32 = 9.0;
const HURRY: f32 = 0.8;
/// How far it winds to the side at most, and the length of one winding, key units.
const WIND: f32 = 0.75;
const WINDING: f32 = 5.0;
/// Key units between two leaves, how far out they sit, and their radius.
const LEAF_EVERY: f32 = 1.7;
const LEAF_OUT: f32 = 0.95;
const LEAF: f32 = 0.28;
/// No light of a leaf reaches further than this, and none of a stem further than its half width and this much.
const REACH: f32 = 0.7;
const STEM_EDGE: f32 = 0.4;
/// Seconds a grown stem stays green, and withers for. Newer ones hurry it by `CROWD` each.
const GREEN: f32 = 2.4;
const WITHER: f32 = 1.5;
const CROWD: f32 = 0.35;
/// Radius of an open flower, and of one under a held key; how fast it opens, per second.
const FLOWER: f32 = 0.5;
const FULL_FLOWER: f32 = 1.9;
const OPEN: f32 = 4.0;
const PIECES: usize = 10;
const MAX_STEMS: usize = 9;

/// How the vines grow, from the settings.
#[derive(Clone, Copy)]
struct Kind {
    /// Radius of an open flower, key units.
    flower: f32,
    /// Leaves and winding, of the usual.
    leaves: f32,
    wind: f32,
    /// Seconds.
    green: f32,
    wither: f32,
}

impl Kind {
    /// Half the width of a stem, key units. A straight one may run between two rows: it is wider, or neither would show it.
    fn half_stem(self) -> f32 {
        0.25 + 0.3 * (1.0 - self.wind).max(0.0)
    }
}

/// A stem and the flower at its end.
struct Stem {
    /// The pressed key. Not `end()`: that one is computed, and misses it by a rounding.
    key: [f32; 2],
    points: [[f32; 2]; PIECES + 1],
    /// Its leaves: how far along (`0.0..1.0`) and where.
    leaves: Vec<(f32, [f32; 2])>,
    /// The two corners of the box that holds all its light but the flower's.
    corners: [[f32; 2]; 2],
    length: f32,
    /// Key units.
    grown: f32,
    held: bool,
    flower: f32,
    /// Seconds since it was grown and let go.
    age: f32,
}

impl Stem {
    fn new(kind: Kind, from: [f32; 2], to: [f32; 2], number: i64) -> Self {
        let length = distance(from, to);
        let mut side = if hash(number, 3, 8) < 0.5 { -1.0 } else { 1.0 };
        // To the side of the way, as a unit vector.
        let aside = if length > 0.0 {
            [(from[1] - to[1]) / length, (to[0] - from[0]) / length]
        } else {
            [0.0, 0.0]
        };
        let windings = (length / WINDING).ceil().max(1.0);
        let wind = WIND.min(length * 0.2) * side * kind.wind;
        let place = |along: f32, out: f32| {
            let [x, y] = mix(from, to, along);
            let out = out + wind * (along * windings * std::f32::consts::PI).sin();
            [x + aside[0] * out, y + aside[1] * out]
        };
        // No leaves: endlessly far apart, so none has room.
        let every = LEAF_EVERY / kind.leaves;
        let count = ((length - 0.8) / every).clamp(0.0, 12.0 * kind.leaves) as usize;
        let leaves: Vec<_> = (0..count)
            .map(|i| {
                side = -side;
                let along = (0.9 + i as f32 * every) / length;
                (along, place(along, side * LEAF_OUT))
            })
            .collect();
        let points: [[f32; 2]; PIECES + 1] =
            std::array::from_fn(|i| place(i as f32 / PIECES as f32, 0.0));
        let reach = REACH.max(kind.half_stem() + STEM_EDGE);
        let mut corners = [[f32::MAX; 2], [f32::MIN; 2]];
        for p in points.iter().chain(leaves.iter().map(|(_, leaf)| leaf)) {
            for axis in 0..2 {
                corners[0][axis] = corners[0][axis].min(p[axis] - reach);
                corners[1][axis] = corners[1][axis].max(p[axis] + reach);
            }
        }
        Self {
            key: to,
            points,
            leaves,
            corners,
            length,
            grown: 0.0,
            held: true,
            flower: 0.25,
            age: 0.0,
        }
    }

    fn end(&self) -> [f32; 2] {
        self.points[PIECES]
    }

    fn advance(&mut self, kind: Kind, dt: f32, newer: usize) {
        self.grown = (self.grown + GROW * (1.0 + HURRY * newer as f32) * dt).min(self.length);
        let goal = if self.held { FULL_FLOWER } else { kind.flower };
        // A bud until the stem is there; a held one opens slowly to its full size.
        if self.grown >= self.length {
            let rate = if self.held { OPEN * 0.3 } else { OPEN };
            self.flower += (goal - self.flower) * (1.0 - (-rate * dt).exp());
            if !self.held {
                self.age += dt * (1.0 + CROWD * newer as f32);
            }
        }
    }

    /// How alive it is `along` its length: from the root on, a dark end creeps after the green.
    fn alive(&self, kind: Kind, along: f32) -> f32 {
        let withered = ((self.age - kind.green) / kind.wither).clamp(0.0, 1.0);
        1.0 - smoothstep(along * 0.6, along * 0.6 + 0.4, withered)
    }

    fn flower(&self, kind: Kind, pos: [f32; 2]) -> f32 {
        cover(self.flower - distance(pos, self.end())) * self.alive(kind, 1.0)
    }

    /// The light of the stem and its leaves at `pos`, where `free` of the key is not under a flower.
    fn light(&self, kind: Kind, pos: [f32; 2], free: f32, glow: &mut Glow) {
        let [low, high] = self.corners;
        if (0..2).any(|axis| pos[axis] < low[axis] || pos[axis] > high[axis]) {
            return;
        }
        let front = if self.length > 0.0 {
            self.grown / self.length
        } else {
            1.0
        };
        let mut near = (f32::MAX, 0.0);
        // No light of the stem reaches past a piece's box: most keys are outside most of them.
        let reach = kind.half_stem() + STEM_EDGE;
        for (i, ends) in self.points.windows(2).enumerate() {
            let [a, b] = [ends[0], ends[1]];
            if (0..2).any(|axis| {
                pos[axis] < a[axis].min(b[axis]) - reach || pos[axis] > a[axis].max(b[axis]) + reach
            }) {
                continue;
            }
            let (d, along) = to_segment(pos, a, b);
            let along = (i as f32 + along) / PIECES as f32;
            if d < near.0 && along <= front + 0.05 {
                near = (d, along);
            }
        }
        let (d, along) = near;
        // The growing tip is bright.
        let tip = if front < 1.0 {
            (1.0 - (front - along) * self.length / 1.2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Full on the stem itself, though it is thinner than a key.
        let stem = (cover(kind.half_stem() - d) * 1.3).min(1.0) * free;
        glow.add(stem * (0.85 + 0.15 * tip) * self.alive(kind, along), 0.0);
        for &(along, leaf) in &self.leaves {
            let lit = cover(LEAF - distance(pos, leaf));
            if lit == 0.0 {
                continue;
            }
            let open = ((front - along) * self.length / 1.5).clamp(0.0, 1.0);
            let level = lit * open * 0.85 * self.alive(kind, along);
            glow.add(level * (1.0 - stem) * free, 0.4);
        }
    }
}

pub(crate) struct Vines {
    colors: Vec<Rgb>,
    speed: f32,
    kind: Kind,
    /// Oldest first.
    stems: Vec<Stem>,
    grown: i64,
}

impl Vines {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let stay = dials.part(&vines::STAY);
        Self {
            colors,
            speed,
            kind: Kind {
                flower: FLOWER * dials.part(&vines::FLOWER),
                leaves: dials.part(&vines::LEAVES),
                wind: dials.part(&vines::WIND),
                green: GREEN * stay,
                wither: WITHER * stay,
            },
            stems: Vec::with_capacity(MAX_STEMS),
            grown: 0,
        }
    }

    fn press(&mut self, pos: [f32; 2], size: [f32; 2]) {
        if let Some(stem) = self.stems.last_mut().filter(|s| s.key == pos) {
            (stem.held, stem.age) = (true, 0.0);
            return;
        }
        let from = match self.stems.last() {
            Some(stem) => stem.end(),
            // The first one comes out of the ground, a little to the side.
            None => {
                let lean = if pos[0] < size[0] / 2.0 { 2.5 } else { -2.5 };
                [pos[0] + lean, size[1] + 0.3]
            }
        };
        make_room(&mut self.stems, MAX_STEMS, |s| s.held);
        self.stems.push(Stem::new(self.kind, from, pos, self.grown));
        self.grown += 1;
    }
}

impl Effect for Vines {
    /// Stems have the first colour, flowers the last, leaves one between. `Next`: `At` while a vine is there,
    /// then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let dt = seconds(ctx, self.speed);
        let last = self.stems.len().saturating_sub(1);
        for (i, stem) in self.stems.iter_mut().enumerate() {
            stem.advance(self.kind, dt, last - i);
        }
        let life = self.kind.green + self.kind.wither;
        self.stems.retain(|s| s.age < life);
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => self.press(pos, ctx.size),
                KeyState::Up => {
                    for stem in self.stems.iter_mut().filter(|s| s.key == pos) {
                        stem.held = false;
                    }
                }
            }
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut glow = Glow::default();
            // Flowers lie over all stems: the colours do not mix.
            let flower = self
                .stems
                .iter()
                .map(|s| s.flower(self.kind, pos))
                .fold(0.0, f32::max);
            glow.add(flower, 1.0);
            for stem in &self.stems {
                stem.light(self.kind, pos, 1.0 - flower, &mut glow);
            }
            glow.put(&self.colors, px);
        }
        if self.stems.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::Scene;

    use super::*;
    use crate::{
        KeyGrid,
        testing::{board_60, down, ms, params, up},
    };

    /// A fresh vine after `slots` were tapped one after the other, and the time it is then.
    fn tapped(grid: &KeyGrid, slots: &[usize]) -> (Vines, Duration) {
        let mut vines = Vines::new(params(Scene::Vines.default_colors(), 1.0));
        let mut out = vec![Rgba::CLEAR; grid.len()];
        let mut t = ms(0);
        for &slot in slots {
            let cell = slot as u16;
            for event in [down(cell, t + ms(100)), up(cell, t + ms(150))] {
                let dt = event.t - t;
                t = event.t;
                vines.render(&grid.ctx(t, dt, &[event]), &mut out);
            }
        }
        (vines, t)
    }

    #[test]
    fn every_release_is_noticed() {
        // The keys of the 60HE+ at their places, as grid cells, so that a slot names its key.
        let mut layout = board_60();
        for (cell, key) in layout.keys.iter_mut().enumerate() {
            key.id = crate::testing::key(cell as u16);
        }
        let grid = KeyGrid::from_layout(&layout);
        let mut out = vec![Rgba::CLEAR; grid.len()];
        for a in 0..grid.len() {
            let (mut vines, mut t) = tapped(&grid, &[a]);
            let asleep = (0..30_000 / 33).any(|_| {
                t += ms(33);
                vines.render(&grid.ctx(t, ms(33), &[]), &mut out) == Next::OnInput
            });
            assert!(asleep, "key {a}: still busy after 30 s");
            // A stem that is not held withers, and a vine of those sleeps.
            for b in 0..grid.len() {
                let (vines, _) = tapped(&grid, &[a, b]);
                assert!(vines.stems.iter().all(|s| !s.held), "key {a} then {b}");
            }
        }
    }
}
