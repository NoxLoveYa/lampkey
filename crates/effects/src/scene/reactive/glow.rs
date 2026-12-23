//! What the slow reactive scenes share: a frame's scene time, soft shapes and a pixel that several shapes add
//! up on.

use led_core::Rgb;

use super::super::tone::{alpha, gradient};
use crate::{FrameCtx, Rgba};

/// Key units over which the edge of a shape fades: about one key, so slow motion glides over the keys.
pub(super) const EDGE: f32 = 0.8;

/// Seconds of scene time since the last frame. Age what is alive by it before taking new presses: after a
/// rest it is long.
pub(super) fn seconds(ctx: &FrameCtx, speed: f32) -> f32 {
    ctx.dt.as_secs_f32() * speed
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
