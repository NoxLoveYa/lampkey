//! A small grid of values over the board, for simulations (waves, fire, goo): write cells, read it at the
//! key centres.

/// Most cells along a side: a full-size board at half-key cells is 46 x 14.
const MAX_SIDE: usize = 64;

/// Values at the points `(x * cell, y * cell)` key units, covering the board. Empty until [`Field::fit`].
pub(crate) struct Field {
    cell: f32,
    cols: usize,
    rows: usize,
    values: Vec<f32>,
}

impl Field {
    /// `cell`: the spacing of the points in key units.
    pub(crate) fn new(cell: f32) -> Self {
        Self {
            cell,
            cols: 0,
            rows: 0,
            values: Vec::new(),
        }
    }

    /// Makes the field cover a board of `size` key units; call it on every render. It is rebuilt (all zero)
    /// only when the size changes.
    pub(crate) fn fit(&mut self, size: [f32; 2]) {
        let side = |len: f32| ((len / self.cell).ceil() as usize + 1).clamp(2, MAX_SIDE);
        let (cols, rows) = (side(size[0]), side(size[1]));
        if (cols, rows) != (self.cols, self.rows) {
            (self.cols, self.rows) = (cols, rows);
            self.values = vec![0.0; cols * rows];
        }
    }

    pub(crate) fn cols(&self) -> usize {
        self.cols
    }

    pub(crate) fn rows(&self) -> usize {
        self.rows
    }

    /// Row by row, `rows() * cols()` values.
    pub(crate) fn values(&self) -> &[f32] {
        &self.values
    }

    pub(crate) fn values_mut(&mut self) -> &mut [f32] {
        &mut self.values
    }

    /// The point `(x, y)` in key units.
    pub(crate) fn point(&self, x: usize, y: usize) -> [f32; 2] {
        [x as f32 * self.cell, y as f32 * self.cell]
    }

    /// The value at a point; outside the grid, the edge's. Call [`Field::fit`] first.
    pub(crate) fn get(&self, x: isize, y: isize) -> f32 {
        let x = x.clamp(0, self.cols as isize - 1) as usize;
        let y = y.clamp(0, self.rows as isize - 1) as usize;
        self.values[y * self.cols + x]
    }

    /// The value at `pos` in key units, blended from the four points around it. Call [`Field::fit`] first.
    pub(crate) fn sample(&self, pos: [f32; 2]) -> f32 {
        let (x, y) = (pos[0] / self.cell, pos[1] / self.cell);
        let (ix, iy) = (x.floor() as isize, y.floor() as isize);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
        mix(
            mix(self.get(ix, iy), self.get(ix + 1, iy), fx),
            mix(self.get(ix, iy + 1), self.get(ix + 1, iy + 1), fx),
            fy,
        )
    }

    /// Adds a round smooth bump: `amount` at `pos`, falling to 0 at `radius` key units.
    pub(crate) fn bump(&mut self, pos: [f32; 2], radius: f32, amount: f32) {
        for y in 0..self.rows {
            for x in 0..self.cols {
                let [px, py] = self.point(x, y);
                let d2 = ((px - pos[0]).powi(2) + (py - pos[1]).powi(2)) / (radius * radius);
                if d2 < 1.0 {
                    self.values[y * self.cols + x] += amount * (1.0 - d2) * (1.0 - d2);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_the_board_and_stays_bounded() {
        let mut f = Field::new(0.5);
        f.fit([15.0, 5.0]);
        assert_eq!((f.cols(), f.rows()), (31, 11));
        f.fit([1.0e9, 0.0]);
        assert_eq!((f.cols(), f.rows()), (MAX_SIDE, 2));
        f.fit([f32::NAN, -1.0]);
        assert_eq!((f.cols(), f.rows()), (2, 2));
    }

    #[test]
    fn sample_blends_the_points_around() {
        let mut f = Field::new(1.0);
        f.fit([2.0, 2.0]);
        f.values_mut()[4] = 1.0; // the middle point (1, 1)
        assert_eq!(f.sample([1.0, 1.0]), 1.0);
        assert_eq!(f.sample([1.5, 1.0]), 0.5);
        assert_eq!(f.sample([1.5, 1.5]), 0.25);
        // Outside is the edge.
        assert_eq!(f.sample([-9.0, 99.0]), 0.0);
        assert_eq!(f.get(-1, -1), f.get(0, 0));
    }

    #[test]
    fn a_bump_is_round_and_fades_out_at_its_radius() {
        let mut f = Field::new(0.5);
        f.fit([6.0, 6.0]);
        f.bump([3.0, 3.0], 2.0, 1.0);
        assert_eq!(f.sample([3.0, 3.0]), 1.0);
        assert_eq!(f.sample([2.0, 3.0]), f.sample([3.0, 4.0]));
        assert!(f.sample([2.0, 3.0]) > f.sample([1.5, 3.0]));
        assert_eq!(f.sample([5.0, 3.0]), 0.0);
    }
}
