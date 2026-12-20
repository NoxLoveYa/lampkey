//! A palette sweeping across the board.

use led_core::{Direction, Rgb};

use super::timing::after_level_change;
use crate::{Effect, FrameCtx, Next, Rgba};

/// Palette laps per second at speed 1.0 (about 3 s for the pattern to pass a point).
const CYCLES_PER_S: f64 = 0.32;
/// Vertical positions count this much of horizontal ones: a lap spans more than the board's height.
const VERTICAL: f32 = 0.6;

pub(crate) struct Wave {
    speed: f32,
    direction: Direction,
    palette: Vec<Rgb>,
}

impl Wave {
    pub(crate) fn new(speed: f32, direction: Direction, palette: Vec<Rgb>) -> Self {
        Self {
            speed,
            direction,
            palette,
        }
    }

    /// The palette at `p` in `0.0..1.0`; the last stop blends back into the first.
    fn sample(&self, p: f32) -> Rgb {
        let n = self.palette.len();
        let pos = p * n as f32;
        let i = (pos as usize).min(n - 1);
        let f = pos - i as f32;
        let (a, b) = (self.palette[i], self.palette[(i + 1) % n]);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * f).round() as u8;
        Rgb::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
    }
}

impl Effect for Wave {
    /// Each key shows the palette at `position - phase`, so the pattern moves toward `direction`.
    /// Positions are the normalized centers, so the lap time is the same on every board size.
    /// Always animating: `At(t + step)`, one color level of the palette's fastest channel.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        if self.palette.is_empty() {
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
            *px = Rgba::opaque(self.sample((along - phase).rem_euclid(1.0)));
        }
        // One lap crosses `palette.len()` segments, each up to 255 levels on one channel.
        let levels_per_lap = 255.0 * self.palette.len() as f32;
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
        Wave::new(1.0, direction, vec![RED, Rgb::new(0, 255, 0), BLUE])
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
    fn speed_and_palette() {
        let g = grid(1, 4);
        let (fast, _) = render(
            &mut Wave::new(2.0, Direction::Right, vec![RED, BLUE]),
            &g,
            after(0.3),
            &[],
        );
        let (slow, _) = render(
            &mut Wave::new(1.0, Direction::Right, vec![RED, BLUE]),
            &g,
            after(0.6),
            &[],
        );
        fast.iter()
            .zip(&slow)
            .for_each(|(a, b)| assert_same(*a, *b));
        // Two stops: red at 0, blue at 0.5, back to red at 1.
        let w = Wave::new(1.0, Direction::Right, vec![RED, BLUE]);
        assert_eq!(w.sample(0.0), RED);
        assert_eq!(w.sample(0.5), BLUE);
        assert_eq!(w.sample(0.25), Rgb::new(128, 0, 128));
        assert_eq!(w.sample(0.999_999), Rgb::new(255, 0, 0));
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
