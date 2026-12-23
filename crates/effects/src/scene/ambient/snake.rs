//! A glowing line that wanders from key to key, never over itself, and grows with every light it eats.

use std::collections::VecDeque;

use led_core::{Rgb, dial::snake};

use super::super::{
    laps::turn,
    noise::hash,
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys per second, and the most one frame moves.
const PACE: f32 = 5.0;
const MAX_STEPS: u32 = 4;
/// Seconds a finished snake takes to go out.
const FADE: f32 = 1.6;

pub(crate) struct Snake {
    colors: Vec<Rgb>,
    speed: f32,
    /// Keys long at the start, and how many it grows per light.
    short: usize,
    growth: usize,
    /// It is done at this part of the board's keys.
    full: f32,
    /// The board the ways below are for.
    board: Vec<[f32; 2]>,
    /// For every key, the keys next to it.
    ways: Vec<Vec<usize>>,
    /// Slots, head first.
    body: VecDeque<usize>,
    /// Keys still to grow.
    hungry: usize,
    food: Option<usize>,
    /// Steps not yet taken: the head is this far on its key.
    due: f32,
    /// Seconds since it was done.
    over: Option<f32>,
    /// Choices so far: the seed of the next.
    made: i64,
}

impl Snake {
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
            short: dials.get(&snake::SHORT) as usize,
            growth: dials.get(&snake::GROW) as usize,
            full: dials.part(&snake::FULL),
            board: Vec::new(),
            ways: Vec::new(),
            body: VecDeque::new(),
            hungry: 0,
            food: None,
            due: 0.0,
            over: None,
            made: 0,
        }
    }

    fn fit(&mut self, ctx: &FrameCtx) {
        if self.board.len() == ctx.keys.len() && positions(ctx).eq(self.board.iter().copied()) {
            return;
        }
        self.board = positions(ctx).collect();
        self.ways = ways(&self.board);
        self.start();
    }

    /// A slot from the shared hash.
    fn pick(&mut self) -> usize {
        self.made += 1;
        (hash(self.made, 0, 0) * self.board.len() as f32) as usize
    }

    fn start(&mut self) {
        self.body.clear();
        self.food = None;
        self.over = None;
        if !self.board.is_empty() {
            let slot = self.pick();
            self.body.push_front(slot);
            self.hungry = self.short - 1;
            self.feed();
        }
    }

    /// Puts a light on a free key.
    fn feed(&mut self) {
        let from = self.pick();
        let n = self.board.len();
        self.food = (0..n)
            .map(|i| (from + i) % n)
            .find(|slot| !self.body.contains(slot));
    }

    /// One key further. The snake is over when it is long enough or has no way out.
    fn step(&mut self) {
        let Some(&head) = self.body.front() else {
            return;
        };
        let full = (self.board.len() as f32 * self.full) as usize;
        let next = (self.body.len() < full.max(self.short))
            .then(|| self.toward_food(head).or_else(|| self.any_way(head)))
            .flatten();
        let Some(next) = next else {
            self.over = Some(0.0);
            return;
        };
        self.body.push_front(next);
        if self.hungry > 0 {
            self.hungry -= 1;
        } else {
            self.body.pop_back();
        }
        if self.food == Some(next) {
            self.hungry += self.growth;
            self.feed();
        }
    }

    /// The first key of the shortest free way to the food. Searched from the food, so the way is known at
    /// the head.
    fn toward_food(&self, head: usize) -> Option<usize> {
        let food = self.food?;
        let mut seen = vec![false; self.board.len()];
        for &slot in &self.body {
            seen[slot] = slot != head;
        }
        seen[food] = true;
        let mut queue = VecDeque::from([food]);
        while let Some(slot) = queue.pop_front() {
            for &next in &self.ways[slot] {
                if next == head {
                    return Some(slot);
                }
                if !seen[next] {
                    seen[next] = true;
                    queue.push_back(next);
                }
            }
        }
        None
    }

    /// The free neighbour with the most room around it.
    fn any_way(&self, head: usize) -> Option<usize> {
        let free = |slot: &&usize| !self.body.contains(slot);
        self.ways[head]
            .iter()
            .filter(free)
            .max_by_key(|&&slot| self.ways[slot].iter().filter(free).count())
            .copied()
    }

    /// Moves everything on by `seconds` of scene time.
    fn run(&mut self, seconds: f32) {
        if let Some(over) = &mut self.over {
            *over += seconds;
            if *over > FADE {
                self.start();
            }
            return;
        }
        self.due = (self.due + seconds * PACE).min(MAX_STEPS as f32 + 0.99);
        while self.due >= 1.0 && self.over.is_none() {
            self.due -= 1.0;
            self.step();
        }
    }
}

/// The keys next to each key: one left and one right in its row, and the nearest one or two in the rows
/// above and below. Both ways for every pair.
fn ways(board: &[[f32; 2]]) -> Vec<Vec<usize>> {
    let mut ways = vec![Vec::new(); board.len()];
    let mut link = |a: usize, b: Option<usize>| {
        if let Some(b) = b.filter(|&b| b != a) {
            for (from, to) in [(a, b), (b, a)] {
                if !ways[from].contains(&to) {
                    ways[from].push(to);
                }
            }
        }
    };
    for (i, &[x, y]) in board.iter().enumerate() {
        let nearest = |fits: &dyn Fn(f32, f32) -> bool| {
            let far = |j: usize| (board[j][0] - x).hypot(board[j][1] - y);
            (0..board.len())
                .filter(|&j| j != i && fits(board[j][0] - x, board[j][1] - y))
                .min_by(|&a, &b| far(a).total_cmp(&far(b)))
        };
        link(i, nearest(&|dx, dy| dy.abs() < 0.3 && dx > 0.0 && dx < 4.0));
        // A function row stands a little apart.
        link(
            i,
            nearest(&|dx, dy| (0.3..1.6).contains(&dy) && dx.abs() < 0.8),
        );
        link(
            i,
            nearest(&|dx, dy| (-1.6..-0.3).contains(&dy) && dx.abs() < 0.8),
        );
    }
    ways
}

impl Effect for Snake {
    /// Head in the first colour, tail in the last; the light it hunts is the last colour too.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fit(ctx);
        self.run(ctx.dt.as_secs_f32() * self.speed);
        let len = self.body.len();
        let left = self.over.map_or(1.0, |over| 1.0 - over / FADE);
        for (i, &slot) in self.body.iter().enumerate() {
            let place = i as f32 / (len.max(2) - 1) as f32;
            // The head fades in and the tail out as it moves on.
            let mut level = (1.0 - 0.75 * place) * left;
            if i == 0 {
                level *= smoothstep(-0.4, 0.6, self.due);
            } else if i + 1 == len && self.hungry == 0 {
                level *= 1.0 - self.due.min(1.0);
            }
            out[slot] = Rgba::opaque(dim(gradient::open(&self.colors, place), level));
        }
        if let Some(food) = self.food.filter(|_| self.over.is_none()) {
            let pulse = 0.75 + 0.25 * turn(time(ctx, self.speed), 0.5).sin();
            out[food] = Rgba::new(gradient::open(&self.colors, 1.0), alpha(pulse));
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testing::grid;

    #[test]
    fn it_eats_grows_and_never_crosses_itself() {
        let g = grid(5, 14);
        let mut snake = Snake::new(Params::new(
            vec![Rgb::WHITE],
            1.0,
            led_core::Direction::Right,
        ));
        snake.fit(&g.ctx(Duration::ZERO, Duration::ZERO, &[]));
        let (mut longest, mut lives) = (0, 0);
        for _ in 0..6000 {
            let head = snake.body[0];
            snake.run(1.0 / PACE);
            let mut slots: Vec<usize> = snake.body.iter().copied().collect();
            assert!(slots.windows(2).all(|p| snake.ways[p[0]].contains(&p[1])));
            assert!(slots[0] == head || slots.get(1) == Some(&head) || slots.len() == 1);
            longest = longest.max(slots.len());
            lives += usize::from(snake.over == Some(0.0));
            slots.sort_unstable();
            slots.dedup();
            assert_eq!(slots.len(), snake.body.len(), "over itself");
        }
        assert!(longest > 20, "{longest}");
        assert!(lives > 1, "it starts again");
    }
}
