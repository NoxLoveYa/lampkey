//! Smooth colour fields from a small grid of nodes: bilinear in 12-bit fixed point with an 8 x 8 ordered dither, so
//! a dark gradient has no bands. Three channels travel in one integer, and a row is only additions.

use slint::Rgb8Pixel;

const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

/// Bits of one channel in the packed integer: 8 whole, 12 of fraction and one to spare.
const LANE: u32 = 21;
const FRACTION: u32 = 12;
const ONE: f32 = 4096.0;

/// What the dither adds to a block, 0 to 1 exclusive, in all three channels.
const DITHER: [[i64; 8]; 8] = {
    let mut out = [[0; 8]; 8];
    let mut i = 0;
    while i < 64 {
        // (rank + 0.5) / 64
        let part = (2 * BAYER[i / 8][i % 8] as i64 + 1) << (FRACTION - 7);
        out[i / 8][i % 8] = part | part << LANE | part << (2 * LANE);
        i += 1;
    }
    out
};

fn pack(v: [f32; 3]) -> i64 {
    v.iter()
        .enumerate()
        .map(|(i, v)| ((v * ONE) as i64) << (LANE * i as u32))
        .sum()
}

/// Steps between nodes are cut to whole fractions, so a value may end up to 0.05 beside the exact one: kept inside
/// this range a channel never runs into the next.
fn safe(v: [f32; 3]) -> [f32; 3] {
    v.map(|v| v.clamp(0.1, 254.9))
}

/// A field of colours, 0 to 255, given at the nodes of a grid `cell` blocks apart. A block is 2 x 2 pixels.
#[derive(Default)]
pub struct Field {
    pub cell: usize,
    pub columns: usize,
    pub nodes: Vec<[f32; 3]>,
    /// The cell row the state below stands in, and the row of blocks in it.
    at: Option<(usize, usize)>,
    state: Vec<Column>,
}

/// One column of cells in a row of blocks: its left value, its step to the right, and what both gain per row.
#[derive(Clone, Copy, Default)]
struct Column {
    value: i64,
    step: i64,
    value_down: i64,
    step_down: i64,
}

impl Field {
    pub fn new(cell: usize, columns: usize, rows: usize) -> Self {
        Self {
            cell,
            columns,
            nodes: vec![[0.0; 3]; columns * rows],
            at: None,
            state: vec![Column::default(); columns],
        }
    }

    /// The nodes changed: the next row starts from them.
    pub fn restart(&mut self) {
        self.at = None;
    }

    fn seek(&mut self, y: usize) {
        let (row, down) = (y / self.cell, y % self.cell);
        if self.at == Some((row, down)) {
            return;
        }
        if down > 0 && self.at == Some((row, down - 1)) {
            for c in &mut self.state {
                c.value += c.value_down;
                c.step += c.step_down;
            }
        } else {
            let k = 1.0 / self.cell as f32;
            let top = &self.nodes[row * self.columns..][..self.columns];
            let below = &self.nodes[(row + 1) * self.columns..][..self.columns];
            for i in 0..self.columns - 1 {
                let (a, b) = (safe(top[i]), safe(top[i + 1]));
                let (c, d) = (safe(below[i]), safe(below[i + 1]));
                let lane = |f: &dyn Fn(usize) -> f32| pack([f(0), f(1), f(2)]);
                let mut column = Column {
                    value: pack(a),
                    step: lane(&|n| (b[n] - a[n]) * k),
                    value_down: lane(&|n| (c[n] - a[n]) * k),
                    step_down: lane(&|n| (d[n] - c[n] - b[n] + a[n]) * k * k),
                };
                column.value += column.value_down * down as i64;
                column.step += column.step_down * down as i64;
                self.state[i] = column;
            }
        }
        self.at = Some((row, down));
    }

    /// Draws the blocks `from..to` of block row `y` into `row`, one row of pixels: the row under it is the same. Rows
    /// drawn one after the other are the cheap case.
    pub fn draw(&mut self, row: &mut [Rgb8Pixel], y: usize, from: usize, to: usize) {
        if from >= to {
            return;
        }
        self.seek(y);
        let dither = &DITHER[y & 7];
        let mut x = from;
        while x < to {
            let start = x;
            let (i, inside) = (x / self.cell, x % self.cell);
            let end = to.min((i + 1) * self.cell);
            let Column { value, step, .. } = self.state[i];
            let mut v = value + step * inside as i64;
            let mut next = || {
                let d = v + dither[x & 7];
                v += step;
                x += 1;
                Rgb8Pixel {
                    r: (d >> FRACTION) as u8,
                    g: (d >> (LANE + FRACTION)) as u8,
                    b: (d >> (2 * LANE + FRACTION)) as u8,
                }
            };
            let last = row.len().min(2 * end);
            let (blocks, half) = row[2 * start..last].as_chunks_mut::<2>();
            for two in blocks {
                *two = [next(); 2];
            }
            // Half a block at the end of an odd row.
            if let [one] = half {
                *one = next();
            }
        }
    }

    /// The exact colour at a point, for the few pixels on an outline.
    pub fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let k = 1.0 / self.cell as f32;
        let (fx, fy) = ((x * k).max(0.0), (y * k).max(0.0));
        let rows = self.nodes.len() / self.columns;
        let (i, j) = (
            (fx as usize).min(self.columns - 2),
            (fy as usize).min(rows - 2),
        );
        let (fx, fy) = (fx - i as f32, fy - j as f32);
        let n = |dx: usize, dy: usize| self.nodes[(j + dy) * self.columns + i + dx];
        let (a, b, c, d) = (n(0, 0), n(1, 0), n(0, 1), n(1, 1));
        std::array::from_fn(|n| {
            let top = a[n] + (b[n] - a[n]) * fx;
            let below = c[n] + (d[n] - c[n]) * fx;
            top + (below - top) * fy
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(field: &mut Field, w: usize, h: usize) -> Vec<Rgb8Pixel> {
        let mut out = vec![Rgb8Pixel::default(); w * h];
        let mut blocks = vec![Rgb8Pixel::default(); 2 * w];
        for (y, row) in out.chunks_exact_mut(w).enumerate() {
            field.draw(&mut blocks, y, 0, w);
            for (one, two) in row.iter_mut().zip(blocks.as_chunks::<2>().0) {
                assert_eq!(two[0], two[1]);
                *one = two[0];
            }
        }
        out
    }

    #[test]
    fn a_whole_colour_stays_exactly_itself() {
        let mut f = Field::new(7, 6, 6);
        f.nodes.fill([23.0, 22.0, 241.0]);
        for p in render(&mut f, 35, 35) {
            assert_eq!((p.r, p.g, p.b), (23, 22, 241));
        }
    }

    #[test]
    fn a_dark_ramp_has_no_bands_and_the_right_mean() {
        // 2 levels over 200 pixels: without the dither, bands 100 pixels wide.
        let mut f = Field::new(10, 21, 9);
        for (i, n) in f.nodes.iter_mut().enumerate() {
            *n = [20.0 + (i % 21) as f32 * 0.1, 0.0, 255.0];
        }
        let out = render(&mut f, 200, 64);
        // Every 8 pixels a little brighter, as it should be: cut to whole levels it would be up to 0.5 beside.
        for x in (0..192).step_by(8) {
            let block = |c: fn(&Rgb8Pixel) -> u8| {
                let sum: u32 = (0..64)
                    .flat_map(|y| (x..x + 8).map(move |x| y * 200 + x))
                    .map(|i| u32::from(c(&out[i])))
                    .sum();
                sum as f32 / 512.0
            };
            let want = 20.0 + (x as f32 + 3.5) * 0.01;
            assert!(
                (block(|p| p.r) - want).abs() < 0.12,
                "{x}: {} for {want}",
                block(|p| p.r)
            );
            assert!(
                block(|p| p.g) < 0.5 && block(|p| p.b) > 254.5,
                "the ends don't wrap"
            );
        }
    }

    #[test]
    fn steep_fields_match_the_exact_values_from_any_start() {
        let mut f = Field::new(9, 5, 5);
        for (i, n) in f.nodes.iter_mut().enumerate() {
            let v = (i * 97 % 256) as f32;
            *n = [v, 255.0 - v, (i * 31 % 256) as f32];
        }
        let whole = render(&mut f, 36, 36);
        for y in 0..36 {
            for x in 0..36 {
                let (p, want) = (whole[y * 36 + x], f.at(x as f32, y as f32));
                for (got, want) in [p.r, p.g, p.b].into_iter().zip(want) {
                    assert!(
                        (f32::from(got) - want).abs() <= 1.2,
                        "{x},{y}: {got} for {want}"
                    );
                }
            }
        }
        // A row drawn alone, from the middle of a cell, is the same row.
        f.restart();
        // It ends with half a block.
        let mut row = vec![Rgb8Pixel::default(); 59];
        f.draw(&mut row, 22, 13, 30);
        for x in 13..30 {
            let (a, b) = (row[2 * x], whole[22 * 36 + x]);
            assert!(a.r.abs_diff(b.r) <= 1 && a.g.abs_diff(b.g) <= 1 && a.b.abs_diff(b.b) <= 1);
        }
    }
}
