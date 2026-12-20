//! Temporal dithering to the grid the SDK sends: the SDK cuts every color to RGB565 (5 bits red and blue, 6 green; it
//! masks the low bits, `r & 0xF8`, `g & 0xFC`, `b >> 3`), so a slow dim fade steps by whole levels. While frames come
//! fast, the part cut off is carried to the key's next frame instead of lost, so the board alternates between the two
//! nearest levels in the right proportion and the eye averages them.
//!
//! The output is 8-bit colors that the SDK's cut leaves exactly at the chosen level (`level << shift`; the top level
//! is 255, so a saturated color and black pass unchanged). Dithering never asks for a frame: it only changes what a
//! frame that is written anyway holds. A key whose color did not change keeps its last output, so a still board is
//! never toggled by the frames of other keys.

use std::time::{Duration, Instant};

use led_core::color::Rgb;

/// Frames closer than this are "fast" (about 40 fps and up; a 60 fps scene writes every 17 to 20 ms). Slower frames
/// are rounded to the nearest level: dithered at 15 fps the alternation would show as flicker.
const FAST_GAP: Duration = Duration::from_millis(25);

/// Bits the SDK cuts off, per channel (red, green, blue).
const SHIFT: [u32; 3] = [3, 2, 3];
/// The highest level of each channel (5, 6 and 5 bits).
const TOP: [u16; 3] = [31, 63, 31];

/// What is known of one key, per channel.
#[derive(Clone, Copy, Default)]
struct Key {
    /// The 8-bit value last seen.
    input: [u8; 3],
    /// The level last chosen for it.
    level: [u8; 3],
    /// What was cut off and is owed to the next frame, in 8-bit units: below `1 << SHIFT`.
    carry: [u8; 3],
}

/// The dithering state of one keyboard.
#[derive(Default)]
pub(crate) struct Dither {
    keys: Vec<Key>,
    out: Vec<Rgb>,
    last_at: Option<Instant>,
}

impl Dither {
    /// The frame to give the SDK for `frame`, written at `now`. Valid until the next call. A frame of another length
    /// starts over; nothing is allocated once the length is known.
    pub fn apply(&mut self, now: Instant, frame: &[Rgb]) -> &[Rgb] {
        if self.keys.len() != frame.len() {
            self.keys.clear();
            self.keys.resize(frame.len(), Key::default());
        }
        let fast = self
            .last_at
            .is_some_and(|t| now.saturating_duration_since(t) <= FAST_GAP);
        self.last_at = Some(now);
        self.out.clear();
        for (key, color) in self.keys.iter_mut().zip(frame) {
            let value = [color.r, color.g, color.b];
            let mut sent = [0; 3];
            for ch in 0..3 {
                if value[ch] != key.input[ch] {
                    key.level[ch] = choose(value[ch], &mut key.carry[ch], ch, fast);
                    key.input[ch] = value[ch];
                }
                sent[ch] = emit(key.level[ch], ch);
            }
            self.out.push(Rgb::new(sent[0], sent[1], sent[2]));
        }
        &self.out
    }
}

/// The level of channel `ch` for the new 8-bit `value`: floor with the carried remainder when `fast`, else the
/// nearest level (which also drops the carry).
fn choose(value: u8, carry: &mut u8, ch: usize, fast: bool) -> u8 {
    let (shift, top) = (SHIFT[ch], TOP[ch]);
    if !fast || value == 0 {
        *carry = 0;
        return ((u16::from(value) + (1 << (shift - 1))) >> shift).min(top) as u8;
    }
    let v = u16::from(value) + u16::from(*carry);
    if v >> shift >= top {
        *carry = 0; // saturated: nothing is owed above the top
        return top as u8;
    }
    *carry = (v & ((1 << shift) - 1)) as u8;
    (v >> shift) as u8
}

/// The 8-bit value that the SDK's cut maps to `level`.
fn emit(level: u8, ch: usize) -> u8 {
    if u16::from(level) == TOP[ch] {
        255
    } else {
        level << SHIFT[ch]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: Duration = Duration::from_millis(17);
    const SLOW: Duration = Duration::from_millis(67);

    /// What the SDK sends for a color: its `encodeColor`, as the three levels.
    fn sdk_levels(c: Rgb) -> [u8; 3] {
        [(c.r & 0xF8) >> 3, (c.g & 0xFC) >> 2, (c.b & 0xF8) >> 3]
    }

    /// Runs `inputs` one color per frame, `gap` apart.
    fn run(inputs: &[Rgb], gap: Duration) -> Vec<Rgb> {
        let mut d = Dither::default();
        let mut now = Instant::now();
        inputs
            .iter()
            .map(|&c| {
                now += gap;
                d.apply(now, &[c])[0]
            })
            .collect()
    }

    #[test]
    fn black_and_saturated_values_pass_exactly_fast_or_slow() {
        let edge = [
            Rgb::BLACK,
            Rgb::WHITE,
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(0, 0, 255),
        ];
        for gap in [FAST, SLOW] {
            // Twice, so the fast path has state.
            let out = run(&[edge, edge].concat(), gap);
            assert_eq!(out, [edge, edge].concat(), "{gap:?}");
        }
        // Back to black from a dithered dim value leaves nothing behind.
        let out = run(
            &[Rgb::new(100, 100, 100), Rgb::new(101, 99, 7), Rgb::BLACK],
            FAST,
        );
        assert_eq!(out[2], Rgb::BLACK);
    }

    #[test]
    fn every_output_lies_on_the_grid_the_sdk_keeps() {
        for v in 0..=255u8 {
            let out = run(&[Rgb::new(v, v, v), Rgb::new(255 - v, v, v)], FAST);
            for c in out {
                // Cutting the output as the SDK does and emitting the level again gives the output back.
                let [r, g, b] = sdk_levels(c);
                assert_eq!(emit(r, 0), c.r);
                assert_eq!(emit(g, 1), c.g);
                assert_eq!(emit(b, 2), c.b);
            }
        }
    }

    #[test]
    fn the_mean_over_many_frames_is_the_input() {
        // A dim fade that moves by one 8-bit step a frame, up and down, so every frame changes.
        let inputs: Vec<Rgb> = (0..600)
            .map(|i| {
                let v = 40 + (i % 2) as u8 + 3 * ((i / 40) % 4) as u8;
                Rgb::new(v, v + 1, v)
            })
            .collect();
        let out = run(&inputs, FAST);
        let mean = |f: &dyn Fn(Rgb) -> u8, c: &[Rgb]| {
            c.iter().map(|&c| f(c) as f64).sum::<f64>() / c.len() as f64
        };
        for (name, f) in [
            ("r", (|c: Rgb| c.r) as fn(Rgb) -> u8),
            ("g", |c| c.g),
            ("b", |c| c.b),
        ] {
            let diff = mean(&f, &out) - mean(&f, &inputs);
            // Half a level of the coarsest channel is 4; the carry keeps it far below.
            assert!(diff.abs() < 0.1, "{name}: {diff}");
        }
        assert!(out.iter().any(|c| c.r != out[0].r), "it does alternate");
    }

    #[test]
    fn a_fade_over_one_level_mixes_the_two_levels() {
        // Red 64 down to 56 is one level for the SDK (8 to 7), which plain cutting shows as one jump. Dithered, the
        // frames in between mix both levels, and their sum follows the input.
        let inputs: Vec<Rgb> = (0..=8).map(|i| Rgb::new(64 - i, 0, 0)).collect();
        let levels: Vec<u8> = run(&inputs, FAST).iter().map(|c| c.r >> 3).collect();
        assert!(levels.iter().all(|l| (7..=8).contains(l)), "{levels:?}");
        assert!(
            levels.iter().filter(|&&l| l == 7).count() >= 3,
            "{levels:?}"
        );
        assert!(
            levels.iter().filter(|&&l| l == 8).count() >= 3,
            "{levels:?}"
        );
        let sent: i32 = levels.iter().map(|&l| i32::from(l) * 8).sum();
        let wanted: i32 = inputs.iter().map(|c| i32::from(c.r)).sum();
        assert!((sent - wanted).abs() < 8, "{sent} vs {wanted}");
    }

    #[test]
    fn output_is_stable_once_the_input_stops_changing() {
        let mut inputs = vec![
            Rgb::new(50, 51, 52),
            Rgb::new(53, 55, 58),
            Rgb::new(61, 33, 20),
        ];
        let last = inputs[2];
        inputs.extend([last; 20]);
        let out = run(&inputs, FAST);
        assert!(out[2..].iter().all(|c| *c == out[2]), "{out:?}");
        // Also when the other keys of the board keep changing.
        let mut d = Dither::default();
        let mut now = Instant::now();
        let mut settled = None;
        for i in 0..40u8 {
            now += FAST;
            let frame = [Rgb::new(61, 33, 20), Rgb::new(i, i, i)];
            let key0 = d.apply(now, &frame)[0];
            if i >= 2 {
                assert_eq!(*settled.get_or_insert(key0), key0);
            }
        }
    }

    #[test]
    fn slow_frames_are_rounded_not_dithered() {
        let inputs: Vec<Rgb> = (0..20)
            .map(|i| {
                let v = 100 + (i % 2) as u8;
                Rgb::new(v, v, v)
            })
            .collect();
        let out = run(&inputs, SLOW);
        // 100 and 101 are 12.5 and 12.6 levels red and 25 and 25.25 green: the nearest, whatever came before.
        assert!(
            out.iter().all(|c| (c.r, c.g, c.b) == (104, 100, 104)),
            "{out:?}"
        );
        // The same input at speed does alternate.
        let out = run(&inputs, FAST);
        assert!(out.iter().any(|c| c.r != out[0].r));
    }

    #[test]
    fn the_first_frame_is_rounded_and_a_new_length_starts_over() {
        let mut d = Dither::default();
        let now = Instant::now();
        assert_eq!(
            d.apply(now, &[Rgb::new(100, 100, 100)])[0],
            Rgb::new(104, 100, 104)
        );
        // Same board, more keys, soon after: the keys start over, and a start is the fast path (floor).
        let out = d.apply(now + FAST, &[Rgb::new(100, 100, 100); 3]);
        assert_eq!(out, [Rgb::new(96, 100, 96); 3]);
    }
}
