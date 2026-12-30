//! The measures of one key over time. Each counts rises after a fall as large; more than [`MOST`] of them within a
//! second is a failure.

use led_core::Rgb;

use super::MOST;

/// Frames in a second.
pub(super) const SECOND: u32 = 60;
const VALUE_SWING: f32 = 102.0 / 255.0;
const LUMINANCE_SWING: f32 = 0.1;
/// Above this luminance the darker state is too bright for a general flash.
const DARK_ENOUGH: f32 = 0.8;
/// Of `(R - G - B) * 320`: more than this is a red transition.
const RED_SWING: f32 = 20.0;
const CHROMA_SWING: f32 = 0.2;
const SATURATED: f32 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Value,
    General,
    Red,
}

/// The last rises of one measure.
#[derive(Clone, Copy, Default)]
struct Rises {
    at: [u32; MOST],
    seen: usize,
}

impl Rises {
    /// Records a rise in `frame`: true when it is the fourth within a second.
    fn add(&mut self, frame: u32) -> bool {
        let over = self.seen >= MOST && frame - self.at[0] < SECOND;
        self.at.rotate_left(1);
        self.at[MOST - 1] = frame;
        self.seen += 1;
        over
    }
}

/// A zigzag over one number: a turn counts when it goes back by more than `swing`.
#[derive(Clone, Copy, Default)]
struct Zigzag {
    started: bool,
    up: bool,
    /// The highest since the last rise, or the lowest since the last fall.
    mark: f32,
}

impl Zigzag {
    /// `Some(low)` when `x` is a rise of at least `swing` from the lowest value since the last fall.
    fn rise(&mut self, x: f32, swing: f32) -> Option<f32> {
        if !std::mem::replace(&mut self.started, true) {
            self.mark = x;
            return None;
        }
        if self.up {
            self.mark = self.mark.max(x);
            if self.mark - x >= swing {
                (self.up, self.mark) = (false, x);
            }
            return None;
        }
        self.mark = self.mark.min(x);
        if x - self.mark < swing {
            return None;
        }
        let low = self.mark;
        (self.up, self.mark) = (true, x);
        Some(low)
    }
}

/// The saturated red state of a colour, and its chromaticity.
#[derive(Clone, Copy)]
struct Seen {
    saturated: bool,
    chroma: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Key {
    value: (Zigzag, Rises),
    general: (Zigzag, Rises),
    red: (Zigzag, Rises),
    /// Whether the lowest point of the red zigzag was saturated red.
    red_low: bool,
    last_hue: Option<Hue>,
    hue: Rises,
}

/// The chromaticity of the last state that was saturated red, or else of the last one that was not.
#[derive(Clone, Copy)]
struct Hue {
    red: bool,
    at: [f32; 2],
}

impl Key {
    /// The colour of this key in `frame`: the kind of flash that is one too many, if any.
    pub(super) fn frame(&mut self, frame: u32, c: Rgb) -> Option<Kind> {
        let [r, g, b] = [c.r, c.g, c.b].map(linear);
        let value = f32::from(c.r.max(c.g).max(c.b)) / 255.0;
        if self
            .value
            .0
            .rise(value, VALUE_SWING - 0.5 / 255.0)
            .is_some()
            && self.value.1.add(frame)
        {
            return Some(Kind::Value);
        }
        let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if let Some(low) = self.general.0.rise(luminance, LUMINANCE_SWING)
            && low < DARK_ENOUGH
            && self.general.1.add(frame)
        {
            return Some(Kind::General);
        }
        let seen = seen(r, g, b);
        // By `(R - G - B) * 320`.
        let redness = (r - g - b).max(0.0) * 320.0;
        if redness <= self.red.0.mark {
            self.red_low = seen.saturated;
        }
        if self.red.0.rise(redness, RED_SWING + 0.001).is_some()
            && (seen.saturated || self.red_low)
            && self.red.1.add(frame)
        {
            return Some(Kind::Red);
        }
        // By chromaticity: a change into saturated red from a colour far from it.
        if let Some(chroma) = seen.chroma {
            match self.last_hue {
                Some(last) if last.red != seen.saturated => {
                    let far = (chroma[0] - last.at[0]).hypot(chroma[1] - last.at[1]) > CHROMA_SWING;
                    if far {
                        self.last_hue = Some(Hue {
                            red: seen.saturated,
                            at: chroma,
                        });
                        if seen.saturated && self.hue.add(frame) {
                            return Some(Kind::Red);
                        }
                    }
                }
                _ => {
                    self.last_hue = Some(Hue {
                        red: seen.saturated,
                        at: chroma,
                    })
                }
            }
        }
        None
    }
}

fn seen(r: f32, g: f32, b: f32) -> Seen {
    let sum = r + g + b;
    // CIE 1976 u', v' of linear sRGB (D65). Black has none.
    let x = 0.4124 * r + 0.3576 * g + 0.1805 * b;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = 0.0193 * r + 0.1192 * g + 0.9505 * b;
    let d = x + 15.0 * y + 3.0 * z;
    Seen {
        saturated: sum > 0.0 && r / sum >= SATURATED,
        chroma: (d > 0.0).then_some([4.0 * x / d, 9.0 * y / d]),
    }
}

/// An sRGB channel in linear light.
pub(super) fn linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests;
