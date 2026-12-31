//! The measures of one key: how often it went up by each in the last second, and whether it changed by one between two
//! moments.

use led_core::Rgb;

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

/// The measures, as indexes into what [`Key::frame`] returns: the brightest channel, WCAG's general flash, and its
/// red flash by each of its two working definitions, `(R - G - B) * 320` and the CIE 1976 UCS chromaticity.
pub(super) const VALUE: usize = 0;
pub(super) const GENERAL: usize = 1;
pub(super) const RED: usize = 2;
pub(super) const HUE: usize = 3;
pub(super) const MEASURES: usize = 4;

/// What the measures read of a colour.
#[derive(Clone, Copy, Default)]
pub(super) struct Sample {
    /// The brightest channel, `0.0..=1.0`.
    value: f32,
    /// Relative luminance.
    pub(super) luminance: f32,
    /// `(R - G - B) * 320`, not below 0.
    redness: f32,
    saturated: bool,
    /// CIE 1976 u', v'. Black has none.
    chroma: Option<[f32; 2]>,
}

impl Sample {
    pub(super) fn of(c: Rgb) -> Self {
        let [r, g, b] = [c.r, c.g, c.b].map(linear);
        let sum = r + g + b;
        // Linear sRGB (D65) to XYZ.
        let x = 0.4124 * r + 0.3576 * g + 0.1805 * b;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = 0.0193 * r + 0.1192 * g + 0.9505 * b;
        let d = x + 15.0 * y + 3.0 * z;
        Self {
            value: f32::from(c.r.max(c.g).max(c.b)) / 255.0,
            luminance: y,
            redness: (r - g - b).max(0.0) * 320.0,
            saturated: sum > 0.0 && r / sum >= SATURATED,
            chroma: (d > 0.0).then_some([4.0 * x / d, 9.0 * y / d]),
        }
    }

    /// The light the WCAG measure `measure` weighs: the luminance, or how red.
    fn level(&self, measure: usize) -> f32 {
        if measure == GENERAL {
            self.luminance
        } else {
            self.redness / 320.0
        }
    }

    /// How much more of that light there is than in `before`.
    pub(super) fn gain(&self, before: &Sample, measure: usize) -> f32 {
        self.level(measure) - before.level(measure)
    }

    /// The least of that light a change of `units` key units gains when each takes one of the two changes of a flash.
    pub(super) fn least_gain(units: f32, measure: usize) -> f32 {
        units
            * if measure == GENERAL {
                LUMINANCE_SWING
            } else {
                RED_SWING / 320.0
            }
    }

    /// Whether going from `before` to this is one of the two changes of a flash by the WCAG measure `measure`: `1.0`
    /// up, `-1.0` down, `0.0` neither.
    pub(super) fn change(&self, before: &Sample, measure: usize) -> f32 {
        let (by, up) = match measure {
            GENERAL => {
                let by = self.luminance - before.luminance;
                let dark = self.luminance.min(before.luminance) < DARK_ENOUGH;
                (dark && by.abs() >= LUMINANCE_SWING, by > 0.0)
            }
            RED => {
                let by = self.redness - before.redness;
                let red = self.saturated || before.saturated;
                (red && by.abs() > RED_SWING, by > 0.0)
            }
            _ => {
                let far = self
                    .chroma
                    .zip(before.chroma)
                    .is_some_and(|(a, b)| far(a, b));
                (self.saturated != before.saturated && far, self.saturated)
            }
        };
        match (by, up) {
            (false, _) => 0.0,
            (true, true) => 1.0,
            (true, false) => -1.0,
        }
    }
}

fn far(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) > CHROMA_SWING
}

/// The rises of the second that ends at the last one, a bit for each frame.
#[derive(Clone, Copy, Default)]
pub(super) struct Rises {
    bits: u64,
    last: u32,
}

impl Rises {
    /// Records a rise in `frame`: how many there are within a second now.
    pub(super) fn add(&mut self, frame: u32) -> u32 {
        let gap = frame - self.last;
        let before = if gap < SECOND { self.bits << gap } else { 0 };
        self.bits = (before | 1) & ((1 << SECOND) - 1);
        self.last = frame;
        self.count()
    }

    pub(super) fn count(self) -> u32 {
        self.bits.count_ones()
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

/// The chromaticity of the last state that was saturated red, or else of the last one that was not.
#[derive(Clone, Copy)]
struct Hue {
    red: bool,
    at: [f32; 2],
}

/// One key over time.
#[derive(Clone, Copy, Default)]
pub(super) struct Key {
    value: Zigzag,
    general: Zigzag,
    red: Zigzag,
    /// Whether the lowest point of the red zigzag was saturated red.
    red_low: bool,
    last_hue: Option<Hue>,
    rises: [Rises; MEASURES],
}

impl Key {
    /// The colour of this key in `frame`: by which measures it rose.
    pub(super) fn frame(&mut self, frame: u32, c: &Sample) -> [bool; MEASURES] {
        let mut rose = [false; MEASURES];
        rose[VALUE] = self
            .value
            .rise(c.value, VALUE_SWING - 0.5 / 255.0)
            .is_some();
        rose[GENERAL] = self
            .general
            .rise(c.luminance, LUMINANCE_SWING)
            .is_some_and(|low| low < DARK_ENOUGH);
        if c.redness <= self.red.mark {
            self.red_low = c.saturated;
        }
        rose[RED] =
            self.red.rise(c.redness, RED_SWING + 0.001).is_some() && (c.saturated || self.red_low);
        // By chromaticity: a change into saturated red from a colour far from it.
        if let Some(chroma) = c.chroma {
            let now = Hue {
                red: c.saturated,
                at: chroma,
            };
            match self.last_hue {
                Some(last) if last.red != now.red => {
                    if far(chroma, last.at) {
                        self.last_hue = Some(now);
                        rose[HUE] = now.red;
                    }
                }
                _ => self.last_hue = Some(now),
            }
        }
        for (rose, rises) in rose.iter().zip(&mut self.rises) {
            if *rose {
                rises.add(frame);
            }
        }
        rose
    }

    /// The rises by `measure` within the second that ends at the last of them.
    pub(super) fn count(&self, measure: usize) -> u32 {
        self.rises[measure].count()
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
