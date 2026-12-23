//! The settings of the scenes with a body that moves over any base (`docs/EFFECT-SETTINGS.md` 5.7).

pub mod silk_ribbon {
    use crate::dial::{Dial, count, keys};

    pub const THICK: Dial = keys("thick", "Thickness", 1.0, 1.6, 3.0);
    pub const SWING: Dial = count("swing", "Rows it swings", 1.0, 4.0, 5.0);
    pub const TWISTS: Dial = count("twists", "Twists", 0.0, 2.0, 4.0);
    pub const RIBBONS: Dial = count("ribbons", "Ribbons", 1.0, 1.0, 2.0);
    pub const ALL: &[Dial] = &[THICK, SWING, TWISTS, RIBBONS];
}
pub mod koi {
    use crate::dial::{Dial, count, keys, percent};

    pub const FISH: Dial = count("fish", "Fish", 1.0, 2.0, 4.0);
    pub const LENGTH: Dial = keys("length", "Length", 3.0, 4.0, 6.0);
    pub const RESTS: Dial = percent("rests", "Rests", 0.0, 100.0, 300.0);
    pub const PATCHES: Dial = count("patches", "Patches", 0.0, 1.0, 3.0);
    pub const ALL: &[Dial] = &[FISH, LENGTH, RESTS, PATCHES];
}
pub mod butterflies {
    use crate::dial::{Dial, count, keys, percent};

    pub const COUNT: Dial = count("count", "Butterflies", 1.0, 3.0, 5.0);
    pub const SIZE: Dial = keys("size", "Wing size", 1.5, 2.0, 3.0);
    pub const BEATS: Dial = count("beats", "Beats a minute", 20.0, 65.0, 100.0);
    pub const SITS: Dial = percent("sits", "Sits down", 0.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[COUNT, SIZE, BEATS, SITS];
}
pub mod pendulum {
    use crate::dial::{Dial, keys, percent};

    pub const SWING: Dial = percent("swing", "Time of a swing", 50.0, 100.0, 250.0);
    pub const SIZE: Dial = keys("size", "Weight size", 1.5, 2.5, 4.0);
    pub const ROD: Dial = percent("rod", "Rod", 0.0, 25.0, 100.0);
    pub const TRAIL: Dial = percent("trail", "Trail", 0.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[SWING, SIZE, ROD, TRAIL];
}
