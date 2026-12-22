//! Randomness without state: a hash of integer points and smooth noise over it. Coordinates are `f64`, so
//! a drift that has run for days stays smooth.

/// A fixed pseudo-random value in `0.0..1.0` for an integer point.
pub(crate) fn hash(x: i64, y: i64, z: i64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ (z as u64).wrapping_mul(0x1656_67b1_9e37_79f9);
    // The splitmix64 finalizer.
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u32 << 24) as f32
}

/// Smooth value noise in `0.0..1.0`: a new random value at every whole point of `x`, `y` and `z`, eased
/// between. `x` and `y` are space, `z` is usually time.
pub(crate) fn noise(x: f64, y: f64, z: f64) -> f32 {
    let split = |v: f64| {
        let base = v.floor();
        let f = (v - base) as f32;
        (base as i64, f * f * (3.0 - 2.0 * f))
    };
    let ((ix, fx), (iy, fy), (iz, fz)) = (split(x), split(y), split(z));
    let mix = |a: f32, b: f32, f: f32| a + (b - a) * f;
    let plane = |iz: i64| {
        let row = |iy: i64| mix(hash(ix, iy, iz), hash(ix + 1, iy, iz), fx);
        mix(row(iy), row(iy + 1), fy)
    };
    mix(plane(iz), plane(iz + 1), fz)
}

/// `octaves` layers of [`noise`], each twice as fine and half as strong, in `0.0..1.0`. The values crowd
/// around 0.5: stretch them with `smoothstep` for contrast.
pub(crate) fn fbm(x: f64, y: f64, z: f64, octaves: u32) -> f32 {
    let (mut sum, mut total, mut amp, mut freq) = (0.0, 0.0, 1.0, 1.0);
    for octave in 0..octaves {
        // Shifted, so the layers' lattice points do not line up.
        let shift = f64::from(octave) * 17.3;
        sum += amp * noise(x * freq + shift, y * freq + shift, z * freq);
        total += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    if total > 0.0 { sum / total } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_fixed_spread_out_and_in_range() {
        assert_eq!(hash(3, -4, 5), hash(3, -4, 5));
        assert_ne!(hash(3, -4, 5), hash(-4, 3, 5));
        let values: Vec<f32> = (0..1000).map(|i| hash(i, 0, 0)).collect();
        assert!(values.iter().all(|v| (0.0..1.0).contains(v)));
        let mean = values.iter().sum::<f32>() / 1000.0;
        assert!((0.45..0.55).contains(&mean), "{mean}");
    }

    #[test]
    fn noise_is_smooth_and_in_range() {
        let mut last = noise(-3.0, 0.4, 100.0);
        for i in 1..600 {
            let v = noise(-3.0 + f64::from(i) * 0.01, 0.4, 100.0);
            assert!((0.0..1.0).contains(&v));
            assert!((v - last).abs() < 0.02, "a jump at step {i}");
            last = v;
        }
        // Far out in time (days), still smooth.
        let (a, b) = (noise(1.5, 1.5, 4.0e6), noise(1.5, 1.5, 4.0e6 + 0.001));
        assert!((a - b).abs() < 0.01);
    }

    #[test]
    fn fbm_stays_in_range() {
        for i in 0..200 {
            let v = fbm(f64::from(i) * 0.37, f64::from(i) * 0.11, 0.0, 4);
            assert!((0.0..1.0).contains(&v));
        }
        assert_eq!(fbm(1.0, 1.0, 1.0, 0), 0.0);
    }
}
