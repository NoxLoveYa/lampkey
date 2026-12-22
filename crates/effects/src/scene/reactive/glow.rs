//! What the slow reactive scenes share: events by position, a frame's scene time, soft shapes and a pixel
//! that several shapes add up on.

use led_core::{KeyState, Rgb};

use super::super::{
    space::key_pos,
    tone::{alpha, gradient},
};
use crate::{FrameCtx, Rgba};

/// Key units over which the edge of a shape fades: about one key, so slow motion glides over the keys.
const EDGE: f32 = 0.8;

/// Seconds of scene time since the last frame. Age what is alive by it before taking new presses: after a
/// rest it is long.
pub(super) fn seconds(ctx: &FrameCtx, speed: f32) -> f32 {
    ctx.dt.as_secs_f32() * speed
}

/// This frame's presses and releases, by the key's position in key units.
pub(super) fn events<'a>(ctx: &'a FrameCtx) -> impl Iterator<Item = ([f32; 2], KeyState)> + 'a {
    ctx.input
        .iter()
        .filter_map(|ev| Some((key_pos(ctx, ev.key)?, ev.state)))
}

pub(super) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// `f` of the way from `a` to `b`.
pub(super) fn between(a: [f32; 2], b: [f32; 2], f: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

/// From `p` to the line `a`..`b`: how far it is, and how far along the nearest point lies (0 at `a`, 1 at
/// `b`).
pub(super) fn to_line(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let len2 = dx * dx + dy * dy;
    let along = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (distance(p, between(a, b, along)), along)
}

/// How much of a key a shape covers whose edge is `inside` key units further out (negative: past the edge).
pub(super) fn cover(inside: f32) -> f32 {
    (inside / EDGE + 0.5).clamp(0.0, 1.0)
}

/// Light from several shapes on one key: it adds up without clipping, the colours mix by strength.
#[derive(Default)]
pub(super) struct Glow {
    level: f32,
    hue: f32,
    weight: f32,
}

impl Glow {
    /// `level` in `0.0..=1.0`; `at` is the place in the colour list.
    pub(super) fn add(&mut self, level: f32, at: f32) {
        if level > 0.0 {
            self.level += (1.0 - self.level) * level.min(1.0);
            self.hue += level * at.clamp(0.0, 1.0);
            self.weight += level;
        }
    }

    pub(super) fn put(&self, colors: &[Rgb], px: &mut Rgba) {
        let a = alpha(self.level);
        if a > 0 {
            *px = Rgba::new(gradient::open(colors, self.hue / self.weight), a);
        }
    }

    /// `put`, but dim light moves up to `by` along the colour list: a pale first colour, dimmed, looks grey.
    pub(super) fn put_cooling(mut self, colors: &[Rgb], by: f32, px: &mut Rgba) {
        self.hue = self.hue.max(by * (1.0 - self.level) * self.weight);
        self.put(colors, px);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_line_stops_at_the_ends() {
        let (a, b) = ([0.0, 0.0], [4.0, 0.0]);
        assert_eq!(to_line([1.0, 2.0], a, b), (2.0, 0.25));
        assert_eq!(to_line([-3.0, 4.0], a, b), (5.0, 0.0));
        assert_eq!(to_line([7.0, 0.0], a, b), (3.0, 1.0));
        assert_eq!(to_line([3.0, 4.0], a, a), (5.0, 0.0));
    }

    #[test]
    fn glow_adds_up_and_mixes_by_strength() {
        let colors = [Rgb::new(200, 0, 0), Rgb::new(0, 0, 200)];
        let shown = |parts: &[(f32, f32)]| {
            let (mut glow, mut px) = (Glow::default(), Rgba::CLEAR);
            for &(level, at) in parts {
                glow.add(level, at);
            }
            glow.put(&colors, &mut px);
            px
        };
        assert_eq!(shown(&[]), Rgba::CLEAR);
        assert_eq!(shown(&[(0.0, 1.0)]), Rgba::CLEAR);
        assert_eq!(shown(&[(1.0, 0.0)]), Rgba::opaque(colors[0]));
        let both = shown(&[(0.5, 0.0), (0.5, 1.0)]);
        assert_eq!(both.rgb, Rgb::new(100, 0, 100));
        assert_eq!(both.a, 191);

        let (mut dim, mut px) = (Glow::default(), Rgba::CLEAR);
        dim.add(0.5, 0.0);
        dim.put_cooling(&colors, 1.0, &mut px);
        assert_eq!(px.rgb, Rgb::new(100, 0, 100));
    }
}
