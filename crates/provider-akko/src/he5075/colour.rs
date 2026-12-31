//! The one colour a whole frame becomes on this board.
//!
//! A plain average fails both ways: a few lit keys drown in the dark ones, and a rainbow that runs over the board
//! averages to a grey that never changes. So each key counts by the fourth power of its brightness, and more the nearer
//! the middle of the board it is, where a running effect is then followed. The result is as bright as the keys that
//! counted, also where their colours differ.

use led_core::{Layout, Rgb};

/// The weight of a key far from the middle. Not zero: a lit key at an edge must still show when all else is dark.
const EDGE: f64 = 0.02;

pub fn one_colour(layout: &Layout, frame: &[Rgb]) -> Rgb {
    let width = f64::from(layout.size[0]).max(1.0);
    let (middle, reach) = (width / 2.0, width / 4.0);
    let mut total = 0.0;
    let mut sum = [0.0; 3];
    let mut brightness = 0.0;
    for (key, colour) in layout.keys.iter().zip(frame) {
        let channels = [colour.r, colour.g, colour.b].map(f64::from);
        let top = channels.into_iter().fold(0.0, f64::max);
        let x = f64::from(key.rect[0]) + f64::from(key.rect[2]) / 2.0;
        let place = (1.0 - (x - middle).abs() / reach).max(EDGE);
        let weight = place * (top / 255.0).powi(4);
        total += weight;
        brightness += weight * top;
        for (sum, channel) in sum.iter_mut().zip(channels) {
            *sum += weight * channel;
        }
    }
    if total <= 0.0 {
        return Rgb::BLACK;
    }
    let mean = sum.map(|s| s / total);
    let top = mean.into_iter().fold(0.0, f64::max);
    let scale = brightness / total / top;
    let [r, g, b] = mean.map(|m| (m * scale).round().clamp(0.0, 255.0) as u8);
    Rgb::new(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = include_str!("../../layouts-untested/akko/5075-v3-he-ansi.json");

    #[test]
    fn still_moving_and_reactive_frames_all_keep_their_colour() {
        let layout = Layout::from_json(LAYOUT).unwrap();
        let n = layout.keys.len();
        for colour in [Rgb::BLACK, Rgb::WHITE, Rgb::new(3, 200, 90)] {
            assert_eq!(one_colour(&layout, &vec![colour; n]), colour);
        }

        // One lit key in the dark, at the edge, shows in full.
        let mut one = vec![Rgb::BLACK; n];
        one[0] = Rgb::new(250, 0, 0);
        assert_eq!(one_colour(&layout, &one), Rgb::new(250, 0, 0));
        // Also over a dim background.
        let mut dim = vec![Rgb::new(0, 0, 30); n];
        dim[0] = Rgb::new(250, 0, 0);
        let shown = one_colour(&layout, &dim);
        assert!(shown.r > 150 && shown.b < 20, "{shown:?}");

        // A rainbow running over the board stays a colour, not a grey, and it changes as it runs.
        let rainbow = |moved: f32| -> Vec<Rgb> {
            let hue = |at: f32| {
                let turn = at.rem_euclid(1.0) * 3.0;
                let up = (turn.fract() * 255.0) as u8;
                match turn as u8 {
                    0 => Rgb::new(255 - up, up, 0),
                    1 => Rgb::new(0, 255 - up, up),
                    _ => Rgb::new(up, 0, 255 - up),
                }
            };
            let width = layout.size[0];
            layout
                .keys
                .iter()
                .map(|k| hue(k.rect[0] / width - moved))
                .collect()
        };
        let shown: Vec<Rgb> = (0..4)
            .map(|i| one_colour(&layout, &rainbow(i as f32 / 4.0)))
            .collect();
        for (i, c) in shown.iter().enumerate() {
            let (top, bottom) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
            assert!(top - bottom > 100, "grey: {c:?}");
            assert_ne!(*c, shown[(i + 1) % shown.len()], "standing still");
        }
    }
}
