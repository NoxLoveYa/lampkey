//! Reactive: every key drops a block. The board is divided into columns one block wide; blocks fall down them, pile
//! up, tip off a tower and fade. A full row glows once and is gone, and what lay on it sinks.

use led_core::{KeyId, KeyState, Rgb, dial::falling_blocks as set};

use super::{
    super::{
        paint::{Nearest, blend, over, vivid},
        space::{events, positions},
        tone::{dim, smoothstep},
        touches::make_room,
    },
    glow::seconds,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds a full row glows.
const CLEAR: f32 = 0.4;
/// Columns a second a block slides off a tower.
const SLIDE: f32 = 9.0;
/// Seconds a block takes to fade at the end.
const FADE: f32 = 0.6;
/// More columns than any board has.
const MAX_COLUMNS: usize = 32;
/// More than this many blocks at once drop the oldest: more than the keys of a board.
const MAX_BLOCKS: usize = 120;

struct Block {
    column: usize,
    /// Rows above the lowest one.
    level: f32,
    /// Columns it still has to slide, after it tipped off the next one.
    off: f32,
    color: Rgb,
    /// While that key is down the block hangs in the air.
    held: Option<KeyId>,
    /// Seconds since it came to lie.
    landed: Option<f32>,
    /// Seconds since its row was full.
    full: Option<f32>,
    /// On its way out through the bottom of the board.
    sinks: bool,
}

impl Block {
    fn lies_at(&self, row: usize) -> bool {
        let lies = self.landed.is_some() && self.full.is_none() && !self.sinks;
        lies && (self.level - row as f32).abs() < 0.01
    }
}

/// All blocks. In each column the lower one comes first.
#[derive(Default)]
struct Pile {
    blocks: Vec<Block>,
    columns: usize,
    /// Rows the pile may have.
    highest: usize,
}

impl Pile {
    fn insert(&mut self, block: Block) {
        let above = |b: &Block| b.column == block.column && !b.sinks && b.level > block.level + 0.5;
        let at = self.blocks.iter().position(above);
        self.blocks.insert(at.unwrap_or(self.blocks.len()), block);
    }

    /// The top of a column, blocks in the air included.
    fn top(&self, column: usize) -> f32 {
        let of = self
            .blocks
            .iter()
            .filter(|b| b.column == column && !b.sinks);
        of.fold(0.0, |top, b| top.max(b.level + 1.0))
    }

    /// The blocks of a column, but those on their way out.
    fn height(&self, column: usize) -> usize {
        let of = self
            .blocks
            .iter()
            .filter(|b| b.column == column && !b.sinks);
        of.filter(|b| b.landed.is_some()).count()
    }

    /// Lets the lowest block of the column fall out of the board.
    fn sink(&mut self, column: usize) {
        let mut of = self.blocks.iter_mut();
        if let Some(b) = of.find(|b| b.column == column && !b.sinks && b.held.is_none()) {
            b.sinks = true;
        }
    }

    /// A new block hanging at `level`. Those at its place and under it make room downwards.
    fn hang(&mut self, column: usize, level: f32, color: Rgb, key: KeyId) {
        let under = |b: &&Block| {
            b.column == column && !b.sinks && b.held.is_none() && b.level <= level + 0.5
        };
        let count = self.blocks.iter().filter(under).count();
        for _ in (level.round().max(0.0) as usize)..count {
            self.sink(column);
        }
        make_room(&mut self.blocks, MAX_BLOCKS, |b| b.held.is_some());
        self.insert(Block {
            column,
            level,
            off: 0.0,
            color,
            held: Some(key),
            landed: None,
            full: None,
            sinks: false,
        });
    }

    /// `dt` seconds go by: blocks age, fall by `fall` rows, land.
    fn run(&mut self, dt: f32, fall: f32, stay: f32) {
        for b in &mut self.blocks {
            for clock in [&mut b.landed, &mut b.full].into_iter().flatten() {
                *clock += dt;
            }
            b.off -= b.off.signum() * b.off.abs().min(SLIDE * dt);
        }
        self.blocks.retain(|b| {
            b.level > -1.0
                && b.landed.is_none_or(|age| age < stay)
                && b.full.is_none_or(|age| age < CLEAR)
        });
        // The top of each column so far, and whether what is there lies still.
        let mut tops = [(0.0f32, true); MAX_COLUMNS];
        for b in &mut self.blocks {
            if b.sinks {
                b.level -= fall;
                continue;
            }
            let (top, firm) = tops[b.column];
            if b.held.is_none() {
                b.level = (b.level - fall).max(top.min(b.level));
                if firm && b.off == 0.0 && b.level <= top + 0.001 {
                    b.landed.get_or_insert(0.0);
                }
            }
            tops[b.column] = (top.max(b.level + 1.0), b.landed.is_some());
        }
        self.settle();
        for row in 0..self.highest {
            let lying = self.blocks.iter().filter(|b| b.lies_at(row)).count();
            if lying == self.columns {
                for b in self.blocks.iter_mut().filter(|b| b.lies_at(row)) {
                    b.full = Some(0.0);
                }
            }
        }
    }

    /// A block that just landed on a tower slides down a lower side of it. On the highest pile it rolls to the nearest
    /// gap, so rows get full; without one it pushes the lowest out.
    fn settle(&mut self) {
        // Where piles may be high, towers may be steep.
        let steep = self.highest.saturating_sub(1).max(1) as f32;
        for i in (0..self.blocks.len()).rev() {
            let Block { column, level, .. } = self.blocks[i];
            if self.blocks[i].landed != Some(0.0) || self.blocks[i].sinks {
                continue;
            }
            // Where both sides are low, columns take turns.
            let sides = if column % 2 == 0 { [1, -1] } else { [-1, 1] };
            let lower = |side: isize, far: usize, by: f32| {
                let to = column.checked_add_signed(side * far as isize);
                to.is_some_and(|to| to < self.columns && self.top(to) <= level - by + 0.5)
            };
            let over = self.height(column) > self.highest;
            let side = sides
                .into_iter()
                .find(|&side| lower(side, 1, steep))
                .or_else(|| {
                    let mut all = (1..self.columns).flat_map(|far| sides.map(|side| (side, far)));
                    let gap = all.find(|&(side, far)| over && lower(side, far, 1.0));
                    gap.map(|(side, _)| side)
                });
            if let Some(side) = side {
                let mut b = self.blocks.remove(i);
                b.column = b.column.saturating_add_signed(side);
                (b.off, b.landed) = (-side as f32, None);
                self.insert(b);
            } else if over {
                self.sink(column);
            }
        }
    }
}

pub(crate) struct FallingBlocks {
    colors: Vec<Rgb>,
    speed: f32,
    width: f32,
    /// Rows a second.
    fall: f32,
    /// Seconds of scene time.
    stay: f32,
    pile: Pile,
    count: usize,
}

impl FallingBlocks {
    pub(crate) fn new(p: Params) -> Self {
        Self {
            width: p.dials.get(&set::WIDTH),
            fall: p.dials.get(&set::FALL),
            stay: p.dials.get(&set::STAY) * p.speed,
            pile: Pile {
                highest: p.dials.get(&set::HIGHEST) as usize,
                ..Pile::default()
            },
            colors: p.colors,
            speed: p.speed,
            count: 0,
        }
    }

    /// The light of a block, and how much it covers.
    fn light(&self, b: &Block) -> (f32, f32) {
        let Some(age) = b.landed else {
            return (1.0, 1.0);
        };
        // It lands bright, and the light bounces once.
        let bounce = 0.2 * (-age / 0.09).exp() * (age * 40.0).cos();
        let fade = FADE.min(self.stay * 0.4);
        (
            0.8 - 0.35 * age / self.stay + bounce,
            ((self.stay - age) / fade).clamp(0.0, 1.0),
        )
    }
}

impl Effect for FallingBlocks {
    /// The blocks take the colours in turn; a full row glows in the first.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let [wide, high] = ctx.size;
        let columns = ((wide / self.width).round() as usize).clamp(1, MAX_COLUMNS);
        self.pile.columns = columns;
        let column = wide / columns as f32;
        // A key on the border of two columns is in the same one in every sum.
        let column_of = |x: f32| ((x / column + 0.001).max(0.0) as usize).min(columns - 1);
        let dt = seconds(ctx, self.speed);
        self.pile.run(dt, self.fall * dt, self.stay);
        for (ev, [x, y]) in events(ctx) {
            let key = ev.key.base();
            for b in &mut self.pile.blocks {
                b.held = b.held.filter(|&k| k != key);
            }
            if ev.state == KeyState::Down {
                let color = self.colors[self.count % self.colors.len()];
                self.count += 1;
                self.pile.hang(column_of(x), high - 0.5 - y, color, key);
            }
        }
        for b in &self.pile.blocks {
            let middle = (b.column as f32 + 0.5 + b.off) * column;
            let at = high - 0.5 - b.level;
            // A little to the left: of two keys equally near, the left one is in the column.
            let aim = middle - 0.01;
            let near = Nearest::to(ctx, |_| aim);
            let (light, cover) = self.light(b);
            let color = if b.held.is_some() {
                vivid(b.color)
            } else {
                b.color
            };
            let (color, cover) = match b.full {
                Some(age) => {
                    let t = age / CLEAR;
                    let glow = smoothstep(0.0, 0.2, t);
                    let color = blend(dim(color, light), self.colors[0], glow);
                    (color, cover.max(glow) * smoothstep(1.0, 0.4, t))
                }
                None => (dim(color, light), cover),
            };
            for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                let rows = (y - at).abs();
                if rows >= 1.0 {
                    continue;
                }
                let away = (x - middle).abs();
                // Where the block is narrower than the keys of a row, it lies on the nearest one.
                let hit = if b.off == 0.0 {
                    column_of(x) == b.column
                } else {
                    away <= column / 2.0
                };
                let nearest = (x - aim).abs() <= near.at(y) + 0.001;
                if hit || (nearest && away < column / 2.0 + 0.7) {
                    over(px, color, (1.0 - rows) * cover);
                }
            }
        }
        if self.pile.blocks.is_empty() {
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
    use super::*;

    const KEY: KeyId = KeyId::Grid(0);

    fn pile(columns: usize) -> Pile {
        Pile {
            columns,
            highest: 3,
            ..Pile::default()
        }
    }

    /// A tap in `column` at the top, and two seconds to come down.
    fn drop_in(pile: &mut Pile, column: usize) {
        pile.hang(column, 4.0, Rgb::WHITE, KEY);
        for b in &mut pile.blocks {
            b.held = None;
        }
        wait(pile, 2.0);
    }

    fn wait(pile: &mut Pile, seconds: f32) {
        for _ in 0..(seconds / 0.05) as usize {
            pile.run(0.05, 0.3, 100.0);
        }
    }

    /// The columns and levels of the blocks, in tenths of a row.
    fn places(pile: &Pile) -> Vec<(usize, i32)> {
        let mut all: Vec<_> = (pile.blocks.iter())
            .map(|b| (b.column, (b.level * 10.0).round() as i32))
            .collect();
        all.sort();
        all
    }

    #[test]
    fn a_held_block_hangs_and_the_next_one_lies_on_the_last() {
        let mut p = pile(8);
        p.hang(2, 3.0, Rgb::WHITE, KEY);
        wait(&mut p, 1.0);
        assert_eq!(places(&p), [(2, 30)]);
        p.blocks[0].held = None;
        wait(&mut p, 1.0);
        drop_in(&mut p, 2);
        assert_eq!(places(&p), [(2, 0), (2, 10)]);
    }

    #[test]
    fn a_tower_tips_over() {
        let mut p = pile(8);
        for _ in 0..3 {
            drop_in(&mut p, 0);
        }
        assert_eq!(
            places(&p),
            [(0, 0), (0, 10), (1, 0)],
            "the third slides off"
        );
    }

    /// Seven of eight columns, three blocks high.
    fn wall() -> Pile {
        let mut p = pile(8);
        for level in 0..3 {
            for column in 0..7 {
                p.insert(Block {
                    column,
                    level: level as f32,
                    off: 0.0,
                    color: Rgb::WHITE,
                    held: None,
                    landed: Some(1.0),
                    full: None,
                    sinks: false,
                });
            }
        }
        p
    }

    #[test]
    fn on_the_highest_pile_a_block_rolls_to_the_gap() {
        let mut p = wall();
        drop_in(&mut p, 3);
        wait(&mut p, 1.0);
        // It filled the lowest row, that row went, and the wall came down by one.
        assert_eq!(p.blocks.len(), 14);
        assert_eq!((p.top(3), p.top(7)), (2.0, 0.0));
    }

    #[test]
    fn without_a_gap_the_lowest_one_leaves() {
        let mut p = wall();
        // A held key hangs its block over the only gap.
        p.hang(7, 4.0, Rgb::WHITE, KeyId::Grid(1));
        p.hang(3, 4.0, Rgb::WHITE, KEY);
        p.blocks
            .iter_mut()
            .for_each(|b| b.held = b.held.filter(|&k| k != KEY));
        wait(&mut p, 2.0);
        assert_eq!((p.blocks.len(), p.top(3)), (22, 3.0));
    }

    #[test]
    fn a_full_row_goes_and_what_lay_on_it_sinks() {
        let mut p = pile(3);
        for column in [0, 0, 1] {
            drop_in(&mut p, column);
        }
        assert_eq!(places(&p), [(0, 0), (0, 10), (1, 0)]);
        drop_in(&mut p, 2);
        assert_eq!(places(&p), [(0, 0)]);
    }

    #[test]
    fn a_key_inside_the_pile_pushes_it_down() {
        let mut p = pile(8);
        drop_in(&mut p, 1);
        p.hang(1, 0.0, Rgb::WHITE, KEY);
        wait(&mut p, 1.0);
        assert_eq!(places(&p), [(1, 0)], "the old one left through the floor");
        assert!(p.blocks[0].held.is_some());
    }
}
