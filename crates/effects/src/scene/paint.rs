//! Paint for shapes that lie in front of each other: what is drawn later hides what is under it. Light that adds up
//! is `canvas.rs`.

use led_core::Rgb;

use super::{space::positions, tone::smoothstep};
use crate::{FrameCtx, Rgba};

/// Lays `color` over the key, hiding `cover` (`0.0..=1.0`) of what is there.
pub(crate) fn over(px: &mut Rgba, color: Rgb, cover: f32) {
    let cover = cover.clamp(0.0, 1.0);
    let below = f32::from(px.a) / 255.0 * (1.0 - cover);
    let all = cover + below;
    let a = (all * 255.0).round() as u8;
    if a == 0 {
        return;
    }
    let ch =
        |new: u8, old: u8| ((f32::from(new) * cover + f32::from(old) * below) / all).round() as u8;
    let old = px.rgb;
    *px = Rgba::new(
        Rgb::new(ch(color.r, old.r), ch(color.g, old.g), ch(color.b, old.b)),
        a,
    );
}

/// `f` of the way from `a` to `b`.
pub(crate) fn blend(a: Rgb, b: Rgb, f: f32) -> Rgb {
    super::tone::gradient::open(&[a, b], f)
}

/// The same hue at full light: for the key under a finger.
pub(crate) fn vivid(c: Rgb) -> Rgb {
    let top = c.r.max(c.g).max(c.b).max(1);
    let ch = |v: u8| (u32::from(v) * 255 / u32::from(top)) as u8;
    Rgb::new(ch(c.r), ch(c.g), ch(c.b))
}

/// More rows than any board has.
const ROWS: usize = 12;

fn row(y: f32) -> usize {
    (y.max(0.0) as usize).min(ROWS - 1)
}

/// How near the nearest key of each row is to a line down the board. Keys are 1 to 6 wide and the rows are shifted:
/// a line one key wide falls between two of them, or on none, unless it looks for its key.
pub(crate) struct Nearest([f32; ROWS]);

impl Nearest {
    /// `x` is where the line crosses the row at `y`.
    pub(crate) fn to(ctx: &FrameCtx, x: impl Fn(f32) -> f32) -> Self {
        let mut near = [f32::MAX; ROWS];
        for [kx, y] in positions(ctx) {
            let row = &mut near[row(y)];
            *row = row.min((kx - x(y)).abs());
        }
        Self(near)
    }

    pub(crate) fn at(&self, y: f32) -> f32 {
        self.0[row(y)]
    }

    /// The light of a line, one key wide, on a key at `y` that is `away` from it. It glides from key to key.
    pub(crate) fn line(&self, y: f32, away: f32) -> f32 {
        let near = self.at(y);
        smoothstep(near + 0.5, near + 0.05, away)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{grid, ms};

    const RED: Rgb = Rgb::new(200, 0, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 200);

    #[test]
    fn paint_hides_what_is_under_it() {
        let mut px = Rgba::CLEAR;
        over(&mut px, RED, 0.0);
        assert_eq!(px, Rgba::CLEAR);
        over(&mut px, RED, 0.5);
        assert_eq!(px, Rgba::new(RED, 128));
        over(&mut px, BLUE, 1.0);
        assert_eq!(px, Rgba::opaque(BLUE));
        over(&mut px, RED, 0.5);
        assert_eq!(px, Rgba::opaque(Rgb::new(100, 0, 100)));
    }

    #[test]
    fn vivid_keeps_the_hue_and_black() {
        assert_eq!(vivid(Rgb::new(100, 50, 0)), Rgb::new(255, 127, 0));
        assert_eq!(vivid(Rgb::BLACK), Rgb::BLACK);
    }

    #[test]
    fn a_line_always_finds_a_key() {
        let g = grid(2, 4);
        let ctx = g.ctx(ms(0), ms(0), &[]);
        for x in [0.0, 0.5, 1.0, 1.3, 3.9] {
            let near = Nearest::to(&ctx, |_| x);
            let lit = positions(&ctx).filter(|&[kx, y]| near.line(y, (kx - x).abs()) > 0.99);
            assert!(lit.count() >= 2, "one in each row at {x}");
        }
    }
}
