//! One color on every key, or a still gradient of several.

use led_core::{Direction, Rgb, dial::still};

use super::gradient;
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// The most of the board's other side a full tilt adds to the way.
const LEAN: f32 = 0.6;

pub(crate) struct Static {
    colors: Vec<Rgb>,
    direction: Direction,
    bands: bool,
    /// Where the middle of the list is, as a part of the board.
    middle: f32,
    /// How far the other axis pushes the colours on.
    tilt: f32,
}

impl Static {
    pub(crate) fn new(
        Params {
            colors,
            direction,
            dials,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            direction,
            bands: dials.get(&still::EDGES) == 1.0,
            middle: dials.part(&still::MIDDLE),
            tilt: dials.part(&still::TILT),
        }
    }

    /// The colour at `p` of the way, `0.0..=1.0`.
    fn color(&self, p: f32) -> Rgb {
        let p = if p < self.middle {
            p * (0.5 / self.middle)
        } else {
            0.5 + (p - self.middle) * (0.5 / (1.0 - self.middle))
        };
        if !self.bands {
            return gradient::open(&self.colors, p);
        }
        let n = self.colors.len();
        self.colors[((p * n as f32) as usize).min(n - 1)]
    }
}

impl Effect for Static {
    /// One color fills the board. Several run as an open gradient along `direction`: the first color
    /// on the keys at the start edge, the last on the keys at the far edge (the first and last key
    /// centers along the axis, so the ends always show). `tilt` leans the axis. Drawn once: `Static`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        if let [only] = self.colors.as_slice() {
            out.fill(Rgba::opaque(*only));
            return Next::Static;
        }
        let along = |[x, y]: &[f32; 2]| match self.direction {
            Direction::Right | Direction::Left => *x + self.tilt * LEAN * *y,
            Direction::Down | Direction::Up => *y + self.tilt * LEAN * *x,
        };
        let (lo, hi) = ctx
            .centers
            .iter()
            .map(along)
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let span = hi - lo;
        let reversed = matches!(self.direction, Direction::Left | Direction::Up);
        for (px, c) in out.iter_mut().zip(ctx.centers) {
            let p = if span > 0.0 {
                (along(c) - lo) / span
            } else {
                0.0
            };
            let p = if reversed { 1.0 - p } else { p };
            *px = Rgba::opaque(self.color(p));
        }
        Next::Static
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::Layout;

    use super::*;
    use crate::{KeyGrid, testing::render};

    const RED: Rgb = Rgb::new(255, 0, 0);
    const GREEN: Rgb = Rgb::new(0, 255, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    #[test]
    fn one_color_fills_every_key_and_never_asks_to_run_again() {
        let grid = KeyGrid::from_layout(&Layout::generic_grid(2, 3));
        let ctx = grid.ctx(Duration::from_secs(3), Duration::from_millis(33), &[]);
        let mut out = vec![Rgba::CLEAR; grid.len()];
        let color = Rgb::new(1, 2, 3);
        let mut e = Static::new(Params::new(vec![color], 1.0, Direction::Right));
        assert_eq!(e.render(&ctx, &mut out), Next::Static);
        assert!(out.iter().all(|px| *px == Rgba::opaque(color)));
        // The direction does not matter for one color.
        let mut e = Static::new(Params::new(vec![color], 1.0, Direction::Up));
        e.render(&ctx, &mut out);
        assert!(out.iter().all(|px| *px == Rgba::opaque(color)));
    }

    fn gradient_row(direction: Direction) -> Vec<Rgba> {
        let g = crate::testing::grid(1, 5);
        let mut e = Static::new(Params::new(vec![RED, GREEN, BLUE], 1.0, direction));
        let (out, next) = render(&mut e, &g, Duration::ZERO, &[]);
        assert_eq!(next, Next::Static);
        out
    }

    #[test]
    fn a_gradient_runs_first_to_last_with_both_ends_exact() {
        let out = gradient_row(Direction::Right);
        assert_eq!(out[0], Rgba::opaque(RED));
        assert_eq!(out[2], Rgba::opaque(GREEN));
        assert_eq!(out[4], Rgba::opaque(BLUE));
        assert!(crate::testing::diff(out[1], Rgba::opaque(Rgb::new(128, 128, 0))) <= 1);
        // Left starts at the right edge.
        let left = gradient_row(Direction::Left);
        let mirrored: Vec<_> = out.iter().rev().copied().collect();
        for (a, b) in left.iter().zip(&mirrored) {
            assert!(crate::testing::diff(*a, *b) <= 1, "{a:?} vs {b:?}");
        }
    }

    #[test]
    fn a_vertical_gradient_runs_down_or_up_and_ignores_the_columns() {
        let g = crate::testing::grid(5, 2);
        let list = vec![RED, GREEN, BLUE];
        let (down, _) = render(
            &mut Static::new(Params::new(list.clone(), 1.0, Direction::Down)),
            &g,
            Duration::ZERO,
            &[],
        );
        assert_eq!((down[0], down[1]), (Rgba::opaque(RED), Rgba::opaque(RED)));
        assert_eq!(down[4], Rgba::opaque(GREEN));
        assert_eq!(down[9], Rgba::opaque(BLUE));
        let (up, _) = render(
            &mut Static::new(Params::new(list, 1.0, Direction::Up)),
            &g,
            Duration::ZERO,
            &[],
        );
        assert_eq!((up[0], up[9]), (Rgba::opaque(BLUE), Rgba::opaque(RED)));
    }

    fn with(id: &str, value: f32, colors: Vec<Rgb>, g: &KeyGrid) -> Vec<Rgba> {
        let mut params = Params::new(colors, 1.0, Direction::Right);
        params.dials.set(still::ALL, id, value);
        render(&mut Static::new(params), g, Duration::ZERO, &[]).0
    }

    #[test]
    fn bands_are_the_listed_colors_and_the_middle_moves() {
        let g = crate::testing::grid(1, 12);
        let bands = with("edges", 1.0, vec![RED, GREEN, BLUE], &g);
        for (i, px) in bands.iter().enumerate() {
            assert_eq!(*px, Rgba::opaque([RED, GREEN, BLUE][i / 4]), "{i}");
        }
        // The green of the middle sits on the third of eleven steps.
        let g = crate::testing::grid(1, 11);
        let moved = with("middle", 20.0, vec![RED, GREEN, BLUE], &g);
        assert!(crate::testing::diff(moved[2], Rgba::opaque(GREEN)) <= 1);
        assert_eq!(
            (moved[0], moved[10]),
            (Rgba::opaque(RED), Rgba::opaque(BLUE))
        );
    }

    #[test]
    fn a_tilt_leans_the_colors_across_the_rows() {
        let g = crate::testing::grid(3, 5);
        let flat = with("tilt", 0.0, vec![RED, BLUE], &g);
        assert_eq!(flat[2], flat[12]);
        let leaning = with("tilt", 100.0, vec![RED, BLUE], &g);
        // Further on in the lower row, and the ends still show.
        assert!(leaning[12].rgb.b > leaning[2].rgb.b);
        assert_eq!(
            (leaning[0], leaning[14]),
            (Rgba::opaque(RED), Rgba::opaque(BLUE))
        );
    }

    #[test]
    fn a_single_column_shows_the_first_color() {
        let g = crate::testing::grid(1, 1);
        let mut e = Static::new(Params::new(vec![RED, BLUE], 1.0, Direction::Right));
        assert_eq!(
            render(&mut e, &g, Duration::ZERO, &[]).0[0],
            Rgba::opaque(RED)
        );
    }
}
