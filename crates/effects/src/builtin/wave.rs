//! The color list as a gradient sweeping across the board.

use led_core::{Direction, Rgb};

use super::{gradient, timing::after_level_change};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Laps of the color list per second at speed 1.0 (about 3 s for the pattern to pass a point).
const CYCLES_PER_S: f64 = 0.32;
/// Vertical positions count this much of horizontal ones: a lap spans more than the board's height.
const VERTICAL: f32 = 0.6;

pub(crate) struct Wave {
    speed: f32,
    direction: Direction,
    colors: Vec<Rgb>,
}

impl Wave {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            ..
        }: Params,
    ) -> Self {
        Self {
            speed,
            direction,
            colors,
        }
    }
}

impl Effect for Wave {
    /// Each key shows the looped color list at `position - phase`, so the pattern moves toward `direction`.
    /// Positions are the normalized centers, so the lap time is the same on every board size.
    /// Always animating: `At(t + step)`, one color level of the fastest channel.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        if self.colors.is_empty() {
            return Next::Static;
        }
        let laps = ctx.t.as_secs_f64() * f64::from(self.speed) * CYCLES_PER_S;
        let phase = laps.fract() as f32;
        for (px, [x, y]) in out.iter_mut().zip(ctx.centers) {
            let along = match self.direction {
                Direction::Right => *x,
                Direction::Left => -*x,
                Direction::Down => *y * VERTICAL,
                Direction::Up => -*y * VERTICAL,
            };
            *px = Rgba::opaque(gradient::looped(
                &self.colors,
                (along - phase).rem_euclid(1.0),
            ));
        }
        // One lap crosses `colors.len()` segments, each up to 255 levels on one channel.
        let levels_per_lap = 255.0 * self.colors.len() as f32;
        after_level_change(ctx.t, CYCLES_PER_S as f32 * self.speed * levels_per_lap)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        KeyGrid,
        testing::{diff, grid, ms, render, secs},
    };

    const RED: Rgb = Rgb::new(255, 0, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    fn wave(direction: Direction) -> Wave {
        Wave::new(Params::new(
            vec![RED, Rgb::new(0, 255, 0), BLUE],
            1.0,
            direction,
        ))
    }

    /// Time for the pattern to move `lap_fraction` of a lap at speed 1.
    fn after(lap_fraction: f32) -> Duration {
        secs(lap_fraction / CYCLES_PER_S as f32)
    }

    fn assert_same(a: Rgba, b: Rgba) {
        assert!(diff(a, b) <= 1, "{a:?} vs {b:?}");
    }

    /// After the pattern moved one key spacing along a line of `n` keys, each key shows what its
    /// neighbor showed.
    fn assert_shifts(g: &KeyGrid, d: Direction, n: u8, step: f32, toward_higher: bool) {
        let mut w = wave(d);
        let (before, _) = render(&mut w, g, ms(0), &[]);
        let (later, _) = render(&mut w, g, after(step), &[]);
        let n = usize::from(n);
        for i in 1..n {
            if toward_higher {
                assert_same(later[i], before[i - 1]);
            } else {
                assert_same(later[i - 1], before[i]);
            }
        }
    }

    #[test]
    fn the_pattern_moves_toward_the_direction() {
        let row = grid(1, 4); // centers 0.125, 0.375, ...: one key is 0.25 of a lap
        assert_shifts(&row, Direction::Right, 4, 0.25, true);
        assert_shifts(&row, Direction::Left, 4, 0.25, false);
        let col = grid(4, 1); // one key is 0.25 of the height, 0.15 of a lap
        assert_shifts(&col, Direction::Down, 4, 0.25 * VERTICAL, true);
        assert_shifts(&col, Direction::Up, 4, 0.25 * VERTICAL, false);
    }

    #[test]
    fn a_whole_lap_is_the_same_frame() {
        let g = grid(2, 5);
        let mut w = wave(Direction::Right);
        let (a, _) = render(&mut w, &g, ms(0), &[]);
        let (b, _) = render(&mut w, &g, after(1.0), &[]);
        a.iter().zip(&b).for_each(|(a, b)| assert_same(*a, *b));
        // And half a lap later it differs.
        let (c, _) = render(&mut w, &g, after(0.5), &[]);
        assert_ne!(a, c);
    }

    #[test]
    fn same_visual_speed_on_small_and_large_boards() {
        // The middle key of a 3-wide board and the 5th of a 9-wide one are both at x = 0.5.
        let (small, large) = (grid(1, 3), grid(1, 9));
        for t in [ms(0), ms(700), ms(2300)] {
            let (a, _) = render(&mut wave(Direction::Right), &small, t, &[]);
            let (b, _) = render(&mut wave(Direction::Right), &large, t, &[]);
            assert_same(a[1], b[4]);
        }
        // Same for the vertical axis.
        let (small, large) = (grid(3, 1), grid(9, 1));
        let (a, _) = render(&mut wave(Direction::Down), &small, ms(900), &[]);
        let (b, _) = render(&mut wave(Direction::Down), &large, ms(900), &[]);
        assert_same(a[1], b[4]);
    }

    #[test]
    fn speed_and_colors() {
        let g = grid(1, 4);
        let (fast, _) = render(
            &mut Wave::new(Params::new(vec![RED, BLUE], 2.0, Direction::Right)),
            &g,
            after(0.3),
            &[],
        );
        let (slow, _) = render(
            &mut Wave::new(Params::new(vec![RED, BLUE], 1.0, Direction::Right)),
            &g,
            after(0.6),
            &[],
        );
        fast.iter()
            .zip(&slow)
            .for_each(|(a, b)| assert_same(*a, *b));
    }

    #[test]
    fn one_color_is_a_solid_band_and_two_loop_back() {
        let g = grid(1, 4);
        for t in [ms(0), ms(900), ms(4100)] {
            let (out, _) = render(
                &mut Wave::new(Params::new(vec![BLUE], 1.0, Direction::Right)),
                &g,
                t,
                &[],
            );
            assert!(out.iter().all(|px| *px == Rgba::opaque(BLUE)), "{t:?}");
        }
        // Two stops, red at 0 and blue half a lap on, back to red a lap on.
        let (out, _) = render(
            &mut Wave::new(Params::new(vec![RED, BLUE], 1.0, Direction::Right)),
            &g,
            after(0.125),
            &[],
        );
        // Key 0 (x = 0.125) is at lap position 0: red.
        assert_same(out[0], Rgba::opaque(RED));
        assert_same(out[2], Rgba::opaque(BLUE)); // x = 0.625, position 0.5
    }

    #[test]
    fn always_asks_for_the_next_frame() {
        let (out, next) = render(&mut wave(Direction::Right), &grid(1, 2), ms(2000), &[]);
        assert!(out.iter().all(|px| px.a == 255));
        match next {
            Next::At(at) => assert!(at > ms(2000) && at <= ms(2010), "{at:?}"),
            other => panic!("{other:?}"),
        }
    }
}
