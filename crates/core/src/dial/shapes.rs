//! The settings of the scenes that open, stack, unfold and take sides (`docs/EFFECT-SETTINGS.md` 5.6).

pub mod zip {
    use crate::dial::{Dial, Unit, count, dial, keys, percent};

    /// To each side.
    pub const REACH: Dial = keys("reach", "How far it opens", 3.0, 15.0, 15.0).step(1.0);
    pub const CLOSE: Dial = dial(
        "close",
        "Time to close",
        Unit::Seconds,
        [0.2, 0.7, 3.0],
        0.1,
    );
    /// Rows, the one of the key among them: an odd number.
    pub const HEIGHT: Dial = count("height", "Rows that open", 1.0, 3.0, 5.0).step(2.0);
    pub const SLIDER: Dial = percent("slider", "Slider", 0.0, 100.0, 100.0);
    pub const ALL: &[Dial] = &[REACH, CLOSE, HEIGHT, SLIDER];
}
pub mod falling_blocks {
    use crate::dial::{Dial, Unit, count, dial, keys};

    pub const WIDTH: Dial = keys("width", "Block width", 1.0, 2.0, 4.0).step(0.5);
    /// Rows a second.
    pub const FALL: Dial = count("fall", "Speed of fall", 2.0, 6.0, 15.0);
    pub const STAY: Dial = dial(
        "stay",
        "Blocks lie for",
        Unit::Seconds,
        [1.0, 6.0, 20.0],
        0.5,
    );
    pub const HIGHEST: Dial = count("highest", "Highest pile", 1.0, 3.0, 4.0);
    pub const ALL: &[Dial] = &[WIDTH, FALL, STAY, HIGHEST];
}
pub mod paper_fan {
    use crate::dial::{Dial, Unit, count, dial, keys};

    pub const SIZE: Dial = keys("size", "Size", 2.0, 4.0, 7.0).step(0.5);
    /// Degrees.
    pub const OPENING: Dial = count("opening", "Opening angle", 60.0, 120.0, 240.0).step(10.0);
    pub const RIBS: Dial = count("ribs", "Ribs", 3.0, 5.0, 9.0);
    pub const FOLD: Dial = dial("fold", "Time to fold", Unit::Seconds, [0.2, 0.5, 2.0], 0.1);
    pub const ALL: &[Dial] = &[SIZE, OPENING, RIBS, FOLD];
}
pub mod tug_of_war {
    use crate::dial::{Dial, Unit, dial, keys, percent};

    pub const PUSH: Dial = keys("push", "Push of a key", 0.3, 1.0, 3.0);
    pub const DRIFT: Dial = dial(
        "drift",
        "Back to middle",
        Unit::Seconds,
        [1.0, 3.0, 15.0],
        0.5,
    );
    /// 0 is the border alone, 100 two full halves.
    pub const GLOW: Dial = percent("glow", "Glow of sides", 0.0, 50.0, 100.0);
    pub const JAGGED: Dial = percent("jagged", "Jagged border", 0.0, 100.0, 100.0);
    pub const ALL: &[Dial] = &[PUSH, DRIFT, GLOW, JAGGED];
}
