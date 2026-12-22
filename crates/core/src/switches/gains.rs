//! The correction model (`docs/SWITCHES.md` §3): three per-channel gains, the largest 1.0, so the
//! output is never above the input and nothing clips.
//!
//! Calibration works on two axes in log2 units: `u` warm/cool and `v` green/magenta.
//!
//! ```text
//! raw = (2^u, 2^-v, 2^-u);  gains = raw / max(raw), clamped to >= 0.25
//! u = log2(r / b) / 2;  v = -log2(g / sqrt(r * b))
//! ```
//!
//! A cyan cast needs `u = v = +0.3`: gains `(1.0, 0.66, 0.66)`.

use crate::color::Rgb;

use super::SwitchError;

/// `[r, g, b]`, each in `0.25..=1.0`, the largest 1.0 (within [`GAIN_TOLERANCE`]).
pub type Gains = [f32; 3];

/// No correction.
pub const NEUTRAL: Gains = [1.0; 3];
/// Smallest gain: a stronger tint is out of range for this model.
pub const GAIN_MIN: f32 = 0.25;
/// How far the largest gain may be from 1.0 (files are written by hand and by other tools).
pub const GAIN_TOLERANCE: f32 = 0.001;
/// The search by blocks keeps `u` and `v` within this.
pub const UV_LIMIT: f32 = 1.2;
/// The furthest `u` and `v` of any gains: beyond them a gain would be under [`GAIN_MIN`]. The two limits meet at
/// `|u| + |v| = 2`, so every point with `|u| <= U_MAX` and `|u| + |v| <= V_MAX` is one correction, and each
/// correction is one point.
pub const U_MAX: f32 = 1.0;
pub const V_MAX: f32 = 2.0;
/// Level of the calibration whites on the board: 63 %. A 0.1 step (7 %) is more than one RGB565 step
/// (5 % at 160), and it stays comfortable. Fixed: it skips the user's brightness and the stored correction.
pub const TEST_LEVEL: u8 = 160;

/// Checks the range and the normalisation of `gains`.
pub fn check_gains(gains: Gains) -> Result<(), SwitchError> {
    let max = gains.iter().copied().fold(f32::MIN, f32::max);
    let ok = gains
        .iter()
        .all(|g| g.is_finite() && (GAIN_MIN..=1.0 + GAIN_TOLERANCE).contains(g))
        && (max - 1.0).abs() <= GAIN_TOLERANCE;
    ok.then_some(()).ok_or(SwitchError::Gains)
}

/// `raw / max(raw)`, clamped to at least [`GAIN_MIN`]. `None` when a value is not finite and positive.
pub fn normalise(raw: [f32; 3]) -> Option<Gains> {
    if !raw.iter().all(|v| v.is_finite() && *v > 0.0) {
        return None;
    }
    let max = raw.iter().copied().fold(f32::MIN, f32::max);
    Some(raw.map(|v| (v / max).clamp(GAIN_MIN, 1.0)))
}

/// Gains of the point `(u, v)`. `u` and `v` clamp to ±[`V_MAX`]; a value that is not finite counts as 0.
pub fn from_uv(uv: [f32; 2]) -> Gains {
    let [u, v] = uv.map(|x| {
        if x.is_finite() {
            x.clamp(-V_MAX, V_MAX)
        } else {
            0.0
        }
    });
    normalise([u.exp2(), (-v).exp2(), (-u).exp2()])
        .expect("2^x of a bounded x is finite and positive")
}

/// The point `(u, v)` of `gains`, ignoring their normalisation. Inverse of [`from_uv`] while no gain was clamped
/// at [`GAIN_MIN`]. Clamped to ±[`U_MAX`] and ±[`V_MAX`]; gains that are not valid give `(0, 0)`.
pub fn to_uv(gains: Gains) -> [f32; 2] {
    if !gains.iter().all(|g| g.is_finite() && *g > 0.0) {
        return [0.0, 0.0];
    }
    let [r, g, b] = gains;
    let u = (r / b).log2() / 2.0;
    let v = -(g / (r * b).sqrt()).log2();
    [u.clamp(-U_MAX, U_MAX), v.clamp(-V_MAX, V_MAX)]
}

/// Per-channel median of `list`, renormalised so the largest is 1.0. The mean of the two middle values when
/// the count is even. `None` for an empty list or values [`normalise`] refuses.
pub fn median(list: &[Gains]) -> Option<Gains> {
    if list.is_empty() {
        return None;
    }
    let channel = |c: usize| {
        let mut v: Vec<f32> = list.iter().map(|g| g[c]).collect();
        v.sort_by(f32::total_cmp);
        let mid = v.len() / 2;
        if v.len() % 2 == 1 {
            v[mid]
        } else {
            (v[mid - 1] + v[mid]) / 2.0
        }
    };
    normalise([channel(0), channel(1), channel(2)])
}

/// The white the board shows for a candidate: [`TEST_LEVEL`] × `gains`.
pub fn test_white(gains: Gains) -> Rgb {
    let level = f32::from(TEST_LEVEL);
    let c = |g: f32| (level * g).round().clamp(0.0, 255.0) as u8;
    Rgb::new(c(gains[0]), c(gains[1]), c(gains[2]))
}

/// The per-channel factor of a frame: `brightness` (clamped to 0..=1) × `gains`.
pub fn factors(brightness: f32, gains: Gains) -> [f32; 3] {
    let f = brightness.clamp(0.0, 1.0);
    gains.map(|g| f * g)
}

/// The oracle of the tests: scales every channel of `frame` by `brightness × gains`, which
/// [`super::Correction::apply`] must equal when no key has its own gains.
#[cfg(test)]
pub(super) fn scale_channels(frame: &mut [Rgb], brightness: f32, gains: Gains) {
    scale_by(frame, factors(brightness, gains));
}

/// Scales every channel of `frame` by the factors `k` (`brightness × gains`, see [`factors`]), in place, without
/// allocating. With unit gains it is exactly the brightness scale (`(v * f).round()`), and `[1.0; 3]` skips the loop.
pub(super) fn scale_by(frame: &mut [Rgb], k: [f32; 3]) {
    if k == [1.0; 3] {
        return;
    }
    let s = |v: u8, k: f32| (f32::from(v) * k).round() as u8;
    for c in frame {
        *c = Rgb::new(s(c.r, k[0]), s(c.g, k[1]), s(c.b, k[2]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    /// `scale_brightness` of the effects crate (`compositor.rs`), the code `scale_channels` replaces.
    fn reference_brightness(v: u8, factor: f32) -> u8 {
        (f32::from(v) * factor.clamp(0.0, 1.0)).round() as u8
    }

    #[test]
    fn largest_gain_is_one_over_the_whole_plane() {
        let steps = (-12..=12).map(|i| i as f32 * 0.1);
        for u in steps.clone() {
            for v in steps.clone() {
                let g = from_uv([u, v]);
                assert!(
                    g.iter().copied().fold(0.0, f32::max) == 1.0,
                    "({u}, {v}) -> {g:?}"
                );
                assert!(
                    g.iter().all(|x| (GAIN_MIN..=1.0).contains(x)),
                    "({u}, {v}) -> {g:?}"
                );
                check_gains(g).unwrap();
            }
        }
    }

    #[test]
    fn the_cyan_example_of_the_spec() {
        let g = from_uv([0.3, 0.3]);
        assert!(near(g[0], 1.0, 1e-6));
        assert!(near(g[1], 0.66, 0.01) && near(g[2], 0.66, 0.01), "{g:?}");
        assert_eq!(from_uv([0.0, 0.0]), NEUTRAL);
    }

    #[test]
    fn uv_roundtrips_while_nothing_is_clamped() {
        for u in (-8..=8).map(|i| i as f32 * 0.1) {
            for v in (-8..=8).map(|i| i as f32 * 0.1) {
                let back = to_uv(from_uv([u, v]));
                assert!(
                    near(back[0], u, 1e-4) && near(back[1], v, 1e-4),
                    "({u}, {v}) -> {back:?}"
                );
            }
        }
        // The inverse ignores the normalisation.
        let g = from_uv([0.2, -0.1]);
        let half = g.map(|x| x * 0.5);
        let (a, b) = (to_uv(g), to_uv(half));
        assert!(near(a[0], b[0], 1e-5) && near(a[1], b[1], 1e-4));
    }

    #[test]
    fn out_of_range_and_broken_input_is_clamped() {
        assert_eq!(from_uv([9.0, -9.0]), from_uv([V_MAX, -V_MAX]));
        assert_eq!(from_uv([f32::NAN, f32::INFINITY]), NEUTRAL);
        let strong = from_uv([UV_LIMIT, 0.0]);
        assert!(
            strong[2] == GAIN_MIN,
            "the blue gain stops at the floor: {strong:?}"
        );
        assert_eq!(to_uv([f32::NAN, 1.0, 1.0]), [0.0, 0.0]);
        assert_eq!(to_uv([1.0, 0.0, 1.0]), [0.0, 0.0]);
        let far = to_uv([1.0, 1.0, 1e-6]);
        assert!(far[0] <= U_MAX);
    }

    #[test]
    fn every_correction_is_a_point_of_its_own_up_to_the_limits() {
        // Three gains, one of them 1.0, down to the smallest gain in the others.
        let steps = || (0..=15).map(|i| GAIN_MIN + i as f32 * 0.05);
        for a in steps() {
            for b in steps() {
                for g in [[1.0, a, b], [a, 1.0, b], [a, b, 1.0]] {
                    let [u, v] = to_uv(g);
                    assert!(
                        u.abs() <= U_MAX && u.abs() + v.abs() <= V_MAX + 1e-4,
                        "{g:?} -> ({u}, {v})"
                    );
                    let back = from_uv([u, v]);
                    assert!(
                        back.iter().zip(g).all(|(x, y)| near(*x, y, 1e-5)),
                        "{g:?} -> {back:?}"
                    );
                }
            }
        }
        assert_eq!(to_uv([GAIN_MIN, 1.0, 1.0]), [-U_MAX, -U_MAX]);
        assert_eq!(to_uv([1.0, GAIN_MIN, 1.0]), [0.0, V_MAX]);
        assert_eq!(to_uv([GAIN_MIN, 1.0, GAIN_MIN]), [0.0, -V_MAX]);
    }

    #[test]
    fn white_stays_neutral_after_correcting_a_known_tint() {
        // A housing that passes (60 %, 100 %, 100 %) of each primary: white becomes cyan.
        for tint in [
            [0.6, 1.0, 1.0],
            [1.0, 0.8, 0.7],
            [0.9, 0.6, 1.0],
            [0.5, 0.7, 0.9],
        ] {
            let gains = normalise(tint.map(|t: f32| 1.0 / t)).unwrap();
            let seen = [0, 1, 2].map(|c| 200.0 * gains[c] * tint[c]);
            assert!(
                seen.iter().all(|s| near(*s, seen[0], 1e-3)),
                "tint {tint:?} gains {gains:?} light {seen:?}"
            );
            // The same through the uv axes (one rounding step of slack: the axes are a log).
            let via_uv = from_uv(to_uv(gains));
            let seen = [0, 1, 2].map(|c| 200.0 * via_uv[c] * tint[c]);
            assert!(
                seen.iter().all(|s| near(*s, seen[0], 0.5)),
                "{tint:?}: {seen:?}"
            );
        }
    }

    #[test]
    fn normalise_scales_to_one_and_refuses_nonsense() {
        assert_eq!(normalise([0.5, 1.0, 0.25]), Some([0.5, 1.0, 0.25]));
        assert_eq!(normalise([2.0, 1.0, 1.0]), Some([1.0, 0.5, 0.5]));
        assert_eq!(normalise([10.0, 1.0, 1.0]), Some([1.0, GAIN_MIN, GAIN_MIN]));
        for bad in [
            [0.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
            [f32::NAN, 1.0, 1.0],
            [f32::INFINITY, 1.0, 1.0],
        ] {
            assert_eq!(normalise(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn check_gains_enforces_the_range_and_the_largest_being_one() {
        for ok in [
            [1.0, 0.66, 0.66],
            [0.25, 1.0, 0.5],
            [1.0, 1.0, 1.0],
            [1.0005, 0.5, 0.5],
            [0.9995, 0.5, 0.5],
        ] {
            check_gains(ok).unwrap_or_else(|_| panic!("{ok:?}"));
        }
        for bad in [
            [0.9, 0.8, 0.7],
            [1.0, 1.0, 0.24],
            [1.0, 1.0, 1.1],
            [1.002, 1.0, 1.0],
            [1.0, 1.0, 0.0],
            [1.0, f32::NAN, 1.0],
            [1.0, f32::INFINITY, 1.0],
            [1.0, 1.0, -0.5],
        ] {
            assert_eq!(check_gains(bad), Err(SwitchError::Gains), "{bad:?}");
        }
    }

    #[test]
    fn median_is_per_channel_and_renormalised() {
        assert_eq!(median(&[]), None);
        assert_eq!(median(&[[1.0, 0.7, 0.6]]), Some([1.0, 0.7, 0.6]));
        // Odd count: the middle of each channel, one outlier does not move it.
        let m = median(&[[1.0, 0.70, 0.60], [1.0, 0.72, 0.62], [1.0, 0.30, 0.90]]).unwrap();
        assert_eq!(m, [1.0, 0.70, 0.62]);
        // Even count: the mean of the middle two.
        let m = median(&[[1.0, 0.6, 0.6], [1.0, 0.8, 0.8]]).unwrap();
        assert!(near(m[1], 0.7, 1e-6) && near(m[2], 0.7, 1e-6));
        // Channels peak in different calibrations: the result is scaled back to 1.0.
        let m = median(&[[1.0, 0.5, 0.5], [0.8, 1.0, 0.8], [0.8, 0.9, 1.0]]).unwrap();
        assert_eq!(m.iter().copied().fold(0.0, f32::max), 1.0, "{m:?}");
        check_gains(m).unwrap();
    }

    #[test]
    fn test_white_is_160_times_the_gains() {
        assert_eq!(test_white(NEUTRAL), Rgb::new(160, 160, 160));
        assert_eq!(test_white([1.0, 0.5, 0.25]), Rgb::new(160, 80, 40));
    }

    #[test]
    fn unit_gains_equal_the_brightness_scale_bit_for_bit() {
        for f in [0.0, 0.003, 0.25, 0.333, 0.5, 0.77, 0.999, 1.0, 1.7, -0.3] {
            let mut frame: Vec<Rgb> = (0..=255u8).map(|v| Rgb::new(v, 255 - v, v / 2)).collect();
            let want: Vec<Rgb> = frame
                .iter()
                .map(|c| {
                    Rgb::new(
                        reference_brightness(c.r, f),
                        reference_brightness(c.g, f),
                        reference_brightness(c.b, f),
                    )
                })
                .collect();
            scale_channels(&mut frame, f, NEUTRAL);
            assert_eq!(frame, want, "factor {f}");
        }
    }

    #[test]
    fn gains_scale_each_channel_and_never_brighten() {
        let mut frame = vec![Rgb::new(255, 255, 255), Rgb::new(100, 100, 100), Rgb::BLACK];
        scale_channels(&mut frame, 1.0, [1.0, 0.5, 0.25]);
        assert_eq!(frame[0], Rgb::new(255, 128, 64));
        assert_eq!(frame[1], Rgb::new(100, 50, 25));
        assert_eq!(frame[2], Rgb::BLACK);

        // Brightness and gains multiply.
        let mut frame = vec![Rgb::new(200, 200, 200)];
        scale_channels(&mut frame, 0.5, [1.0, 0.5, 0.25]);
        assert_eq!(frame[0], Rgb::new(100, 50, 25));

        // Every input, every valid gain: never above the input.
        for v in 0..=255u8 {
            let mut f = [Rgb::new(v, v, v)];
            scale_channels(&mut f, 1.0, from_uv([0.7, -0.4]));
            assert!(f[0].r <= v && f[0].g <= v && f[0].b <= v);
        }
    }
}
