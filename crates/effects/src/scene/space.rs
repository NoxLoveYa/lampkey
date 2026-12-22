//! Where and when: keys in key units (1 = one plain key), the direction as a vector, the scene's own time.

use led_core::{Direction, KeyEvent, KeyId};

use crate::FrameCtx;

/// Seconds on the scene's clock: the engine's time, scaled by `speed`. `f64`, since the engine runs for days.
pub(crate) fn time(ctx: &FrameCtx, speed: f32) -> f64 {
    ctx.t.as_secs_f64() * f64::from(speed)
}

/// Centers of the keys in key units, in frame order (`out`'s order).
pub(crate) fn positions<'a>(ctx: &FrameCtx<'a>) -> impl Iterator<Item = [f32; 2]> + 'a {
    let [w, h] = ctx.size;
    ctx.centers.iter().map(move |&[x, y]| [x * w, y * h])
}

/// Where a physical key is, in key units: the middle of its LEDs (a space bar may have several). `None` when the
/// layout lacks it.
pub(crate) fn key_pos(ctx: &FrameCtx, key: KeyId) -> Option<[f32; 2]> {
    let (mut sum, mut n) = ([0.0, 0.0], 0.0);
    for (_, [x, y]) in ctx
        .keys
        .iter()
        .zip(positions(ctx))
        .filter(|(k, _)| k.base() == key.base())
    {
        sum = [sum[0] + x, sum[1] + y];
        n += 1.0;
    }
    (n > 0.0).then(|| [sum[0] / n, sum[1] / n])
}

/// This frame's key events, each with its key's place in key units: the LED nearest to the middle of the key,
/// so a point of light drawn there always lands on one. Keys the layout lacks are left out.
pub(crate) fn events<'a>(ctx: &'a FrameCtx) -> impl Iterator<Item = (&'a KeyEvent, [f32; 2])> + 'a {
    ctx.input.iter().filter_map(|ev| {
        let middle = key_pos(ctx, ev.key)?;
        let pos = ctx
            .keys
            .iter()
            .zip(positions(ctx))
            .filter(|(k, _)| k.base() == ev.key.base())
            .map(|(_, pos)| pos)
            .min_by(|&a, &b| distance(a, middle).total_cmp(&distance(b, middle)))?;
        Some((ev, pos))
    })
}

pub(crate) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// `f` of the way from `a` to `b`.
pub(crate) fn mix(a: [f32; 2], b: [f32; 2], f: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

/// The unit vector of `direction`, `y` down as in the layouts.
pub(crate) fn heading(direction: Direction) -> [f32; 2] {
    match direction {
        Direction::Left => [-1.0, 0.0],
        Direction::Right => [1.0, 0.0],
        Direction::Up => [0.0, -1.0],
        Direction::Down => [0.0, 1.0],
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::KeyState;

    use super::*;
    use crate::testing::{bar_grid, grid, named};

    #[test]
    fn an_event_lands_on_an_led_of_its_key() {
        let g = bar_grid(true);
        let input = [named(KeyId::Space, KeyState::Down, Duration::ZERO)];
        let ctx = g.ctx(Duration::ZERO, Duration::ZERO, &input);
        assert_eq!(events(&ctx).next().unwrap().1, [2.5, 1.5]);
    }

    #[test]
    fn positions_are_in_key_units() {
        let g = grid(3, 4);
        let ctx = g.ctx(Duration::from_secs(3), Duration::ZERO, &[]);
        let all: Vec<_> = positions(&ctx).collect();
        assert_eq!(all[0], [0.5, 0.5]);
        assert_eq!(all[11], [3.5, 2.5]);
        assert_eq!(time(&ctx, 2.0), 6.0);
    }

    #[test]
    fn a_segmented_space_bar_is_one_key_at_its_middle() {
        let g = bar_grid(true);
        let ctx = g.ctx(Duration::ZERO, Duration::ZERO, &[]);
        assert_eq!(key_pos(&ctx, KeyId::Space), Some([2.5, 1.5]));
        assert_eq!(key_pos(&ctx, KeyId::SpaceLed(1)), Some([2.5, 1.5]));
        assert_eq!(key_pos(&ctx, KeyId::KeyA), Some([0.5, 0.5]));
        assert_eq!(key_pos(&ctx, KeyId::KeyZ), None);
    }
}
