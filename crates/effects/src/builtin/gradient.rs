//! A color list read as a gradient, shared by every effect that takes the user's colors.

use led_core::Rgb;

/// Blend of `a` and `b`, `f` in `0.0..=1.0` (0 is `a`).
fn mix(a: Rgb, b: Rgb, f: f32) -> Rgb {
    let ch = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * f).round() as u8;
    Rgb::new(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b))
}

/// The list at `p` in `0.0..=1.0` as an open gradient: `p = 0` is the first color, `p = 1` the last,
/// the others evenly between. An empty list is black (specs are validated to have at least one).
pub(crate) fn open(colors: &[Rgb], p: f32) -> Rgb {
    let n = colors.len();
    if n < 2 {
        return colors.first().copied().unwrap_or(Rgb::BLACK);
    }
    let pos = p.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (pos as usize).min(n - 2);
    mix(colors[i], colors[i + 1], pos - i as f32)
}

/// The list at `p` as a loop, one lap per `0.0..1.0`: stop `i` sits at `i / n` and the last blends back into the
/// first.
pub(crate) fn looped(colors: &[Rgb], p: f32) -> Rgb {
    let n = colors.len();
    if n == 0 {
        return Rgb::BLACK;
    }
    let pos = p.rem_euclid(1.0) * n as f32;
    let i = (pos as usize).min(n - 1);
    mix(colors[i], colors[(i + 1) % n], pos - i as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb::new(255, 0, 0);
    const GREEN: Rgb = Rgb::new(0, 255, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    #[test]
    fn open_hits_every_stop_and_blends_between() {
        let list = [RED, GREEN, BLUE];
        assert_eq!(open(&list, 0.0), RED);
        assert_eq!(open(&list, 0.5), GREEN);
        assert_eq!(open(&list, 1.0), BLUE);
        assert_eq!(open(&list, 0.25), Rgb::new(128, 128, 0));
        // Out of range stays on the ends.
        assert_eq!((open(&list, -3.0), open(&list, 7.0)), (RED, BLUE));
    }

    #[test]
    fn looped_wraps_the_last_stop_into_the_first() {
        let list = [RED, GREEN, BLUE];
        assert_eq!(looped(&list, 0.0), RED);
        assert_eq!(looped(&list, 1.0 / 3.0), GREEN);
        assert_eq!(looped(&list, 2.0 / 3.0), BLUE);
        assert_eq!(looped(&list, 5.0 / 6.0), Rgb::new(128, 0, 128));
        assert_eq!(looped(&list, 0.999_999), RED);
        // Any lap.
        assert_eq!(looped(&list, 7.0 + 2.0 / 3.0), BLUE);
        assert_eq!(looped(&list, -1.0 / 6.0), Rgb::new(128, 0, 128));
    }

    #[test]
    fn one_color_is_that_color_and_nothing_does_not_panic() {
        for p in [0.0, 0.3, 1.0] {
            assert_eq!(open(&[BLUE], p), BLUE);
            assert_eq!(looped(&[BLUE], p), BLUE);
        }
        assert_eq!((open(&[], 0.5), looped(&[], 0.5)), (Rgb::BLACK, Rgb::BLACK));
    }
}
