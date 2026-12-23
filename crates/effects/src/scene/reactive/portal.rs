//! Reactive: a press opens two linked rings, one at the key and one half a board away in the mirrored row, both
//! black inside. Bolts of light dive into the first and come out of the second, for as long as the key is down.

use led_core::{KeyState, Rgb, dial::portal};

use super::{
    super::{
        canvas::Canvas,
        space::{distance, events, heading},
        tone::smoothstep,
        touches::make_room,
    },
    glow::seconds,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Pairs open at once: the next press closes the oldest.
const ALIVE: usize = 2;
/// Seconds at speed 1.0: a pair stays open this long at least; to open, to close, and to close for a new one.
const OPEN: f32 = 0.85;
const UNFOLD: f32 = 0.16;
const CLOSE: f32 = 0.3;
const MAKE_WAY: f32 = 0.1;
/// Radius of a ring, key units.
const RADIUS: f32 = 1.25;
/// Seconds between bolts, and before the first.
const EVERY: f32 = 0.5;
const FIRST: f32 = 0.05;
/// A bolt: key units per second, and its way on each side.
const PACE: f32 = 17.0;
const WAY: f32 = 4.5;
/// Seconds the pressed key flares.
const FLARE: f32 = 0.2;
/// More than this many presses at once drop the oldest.
const MAX_PAIRS: usize = 8;

struct Pair {
    gates: [[f32; 2]; 2],
    /// Counts the presses: picks the colours.
    order: usize,
    down: bool,
    age: f32,
    /// Seconds the key was down, or has been until now.
    held: f32,
    /// `0.0..=1.0`.
    open: f32,
}

impl Pair {
    /// How far the ring `i` is open: the far one follows a moment later.
    fn gate(&self, i: usize) -> f32 {
        smoothstep([0.0, 0.3][i], 1.0, self.open)
    }
}

pub(crate) struct Portal {
    colors: Vec<Rgb>,
    speed: f32,
    /// Where the bolts fly.
    way: [f32; 2],
    radius: f32,
    every: f32,
    /// Length of a bolt, key units.
    length: f32,
    stay: f32,
    /// Oldest first.
    pairs: Vec<Pair>,
    count: usize,
    canvas: Canvas,
}

impl Portal {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        Self {
            colors,
            // Real seconds: more often at a high speed would be a strobe on a held key.
            every: EVERY / dials.part(&portal::BOLTS) * speed.max(1.0),
            speed,
            way: heading(direction),
            radius: RADIUS * dials.part(&portal::SIZE),
            length: dials.get(&portal::LENGTH),
            stay: OPEN * dials.part(&portal::STAY),
            pairs: Vec::with_capacity(MAX_PAIRS),
            count: 0,
            canvas: Canvas::new(),
        }
    }

    fn advance(&mut self, dt: f32) {
        // Those of held keys first, then the newest ones.
        let holding = self.pairs.iter().filter(|p| p.down).count();
        let (mut held, mut free) = (ALIVE, ALIVE.saturating_sub(holding));
        for pair in self.pairs.iter_mut().rev() {
            let left = if pair.down { &mut held } else { &mut free };
            let alive = *left > 0;
            *left = left.saturating_sub(1);
            pair.age += dt;
            if pair.down {
                pair.held += dt;
            }
            pair.open = if alive && (pair.down || pair.age < self.stay) {
                (pair.open + dt / UNFOLD).min(1.0)
            } else {
                let close = if alive { CLOSE } else { MAKE_WAY };
                (pair.open - dt / close).max(0.0)
            };
        }
        self.pairs
            .retain(|p| p.down || p.open > 0.0 || p.age < FLARE);
    }

    fn press(&mut self, pos: [f32; 2], size: [f32; 2]) {
        make_room(&mut self.pairs, MAX_PAIRS, |p| p.down);
        self.pairs.push(Pair {
            gates: [pos, partner(pos, size)],
            order: self.count,
            down: true,
            age: 0.0,
            held: 0.0,
            open: 0.0,
        });
        self.count = self.count.wrapping_add(1);
    }
}

/// The other end of a portal: half a board on, round the edge, in the mirrored row.
fn partner([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 2] {
    [(x + w / 2.0).rem_euclid(w.max(1.0)), h - y]
}

impl Effect for Portal {
    /// The way in is one colour, the way out the next of the list: the first pair of neighbours, then the next
    /// press takes the next one. A bolt changes colour on its way through.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.advance(seconds(ctx, self.speed));
        for (ev, pos) in events(ctx) {
            // A key is down once: a second press without a release lets go of the first.
            for pair in self.pairs.iter_mut().filter(|p| p.gates[0] == pos) {
                pair.down = false;
            }
            if ev.state == KeyState::Down {
                self.press(pos, ctx.size);
            }
        }
        self.canvas.begin(ctx);
        let steps = self.colors.len().saturating_sub(1).max(1);
        for (n, pair) in self.pairs.iter().enumerate() {
            let from = pair.order % steps;
            let ends = [from, from + 1].map(|i| {
                let i = i.min(self.colors.len().saturating_sub(1));
                self.colors.get(i).copied().unwrap_or(Rgb::BLACK)
            });
            let newer = &self.pairs[n + 1..];
            for (i, (gate, color)) in pair.gates.into_iter().zip(ends).enumerate() {
                let open = pair.gate(i);
                let radius = self.radius * open;
                // It turns no faster above speed 1.
                let age = pair.age / self.speed.max(1.0);
                let turn = if i == 0 { age } else { -age } * 6.0;
                self.canvas
                    .veil(|p| open * smoothstep(radius + 0.2, radius - 0.4, distance(p, gate)));
                self.canvas.paint(|p| {
                    let (dx, dy) = (p[0] - gate[0], p[1] - gate[1]);
                    let r = dx.hypot(dy);
                    if r > radius + 1.0 {
                        return None;
                    }
                    // A newer ring lies on top, black inside: no light of this one in it.
                    let covered = newer.iter().any(|other| {
                        (0..2).any(|i| {
                            let open = other.gate(i);
                            open > 0.5 && distance(p, other.gates[i]) < self.radius * open + 0.5
                        })
                    });
                    if covered {
                        return None;
                    }
                    // A ring with a brighter part that runs round it.
                    let ring = smoothstep(0.75, 0.2, (r - radius).abs());
                    let run = 0.5 + 0.5 * (dy.atan2(dx) - turn).cos();
                    Some((ring * open * (0.5 + 0.5 * run * run), color))
                });
            }
            let flare = (1.0 - pair.age / FLARE).max(0.0);
            self.canvas.dot(pair.gates[0], 1.0, flare, ends[0]);
            let last = ((pair.held - FIRST) / self.every).max(0.0) as i64;
            let first = ((pair.age - FIRST - (2.0 * WAY + self.length) / PACE) / self.every)
                .ceil()
                .max(0.0) as i64;
            for k in first..=last {
                // From `-WAY` to 0 it flies at the first ring, from 0 to `WAY` away from the second.
                let head = (pair.age - FIRST - k as f32 * self.every) * PACE - WAY;
                for (i, from, to) in [(0, -WAY, 0.0), (1, 0.0, WAY)] {
                    let (a, b) = ((head - self.length).clamp(from, to), head.clamp(from, to));
                    if b - a < 0.01 {
                        continue;
                    }
                    let gate = pair.gates[i];
                    let place = |s: f32| [gate[0] + self.way[0] * s, gate[1] + self.way[1] * s];
                    let level = (1.0 - 0.6 * (head.abs() / WAY).min(1.0)) * pair.gate(i);
                    self.canvas
                        .streak(place(a), place(b), 0.75, [0.1, 0.95 * level], ends[i]);
                }
            }
        }
        self.canvas.show(out);
        if self.pairs.is_empty() {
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
    use led_core::Direction;

    use super::*;

    #[test]
    fn the_far_end_is_half_a_board_away_and_mirrored() {
        assert_eq!(partner([2.0, 0.5], [15.0, 5.0]), [9.5, 4.5]);
        assert_eq!(partner([9.5, 2.5], [15.0, 5.0]), [2.0, 2.5]);
    }

    #[test]
    fn at_most_two_pairs_are_open_and_a_held_key_keeps_its_own() {
        let mut portal = Portal::new(Params::new(vec![Rgb::WHITE], 1.0, Direction::Right));
        for x in [1.5, 4.5, 7.5, 10.5] {
            portal.press([x, 2.5], [15.0, 5.0]);
            // The first key stays down, the others are taps.
            if let Some(tap) = portal.pairs.last_mut().filter(|_| x > 2.0) {
                tap.down = false;
            }
            for _ in 0..12 {
                portal.advance(1.0 / 60.0);
            }
        }
        let open: Vec<f32> = portal.pairs.iter().map(|p| p.gates[0][0]).collect();
        assert_eq!(open, [1.5, 10.5]);
        assert!(portal.pairs.iter().all(|p| p.open == 1.0));
    }
}
