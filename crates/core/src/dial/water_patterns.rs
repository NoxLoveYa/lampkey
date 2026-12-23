//! The settings of the water and pattern scenes (`docs/EFFECT-SETTINGS.md` 5.3).

pub mod pool_light {
    use crate::dial::{Dial, percent};

    pub const MESH: Dial = percent("mesh", "Mesh size", 70.0, 100.0, 200.0);
    pub const LINE: Dial = percent("line", "Line width", 60.0, 100.0, 150.0);
    pub const FLOOR: Dial = percent("floor", "Water light", 12.0, 12.0, 40.0);
    pub const DRIFT: Dial = percent("drift", "Drift", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[MESH, LINE, FLOOR, DRIFT];
}
pub mod tide {
    use crate::dial::{Dial, percent, seconds};

    pub const REST_LOW: Dial = seconds("rest_low", "Rest when low", 10.0);
    pub const REST_HIGH: Dial = seconds("rest_high", "Rest when high", 10.0);
    pub const LOW: Dial = percent("low", "Lowest point", 10.0, 12.0, 60.0);
    pub const HIGH: Dial = percent("high", "Highest point", 40.0, 88.0, 100.0).above("low", 20.0);
    pub const UNEVEN: Dial = percent("uneven", "Uneven waves", 0.0, 100.0, 200.0);
    pub const FOAM: Dial = percent("foam", "Foam", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[REST_LOW, REST_HIGH, LOW, HIGH, UNEVEN, FOAM];
}
pub mod rain {
    use crate::dial::{Dial, keys, percent};

    pub const DROPS: Dial = percent("drops", "Drops", 30.0, 100.0, 140.0);
    pub const TAIL: Dial = keys("tail", "Drop length", 1.0, 2.6, 5.0);
    pub const WIND: Dial = percent("wind", "Wind", 0.0, 100.0, 400.0);
    pub const SPLASH: Dial = percent("splash", "Splash", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[DROPS, TAIL, WIND, SPLASH];
}
pub mod snowfall {
    use crate::dial::{Dial, percent};

    pub const FLAKES: Dial = percent("flakes", "Flakes", 30.0, 100.0, 250.0);
    pub const SIZE: Dial = percent("size", "Flake size", 70.0, 100.0, 160.0);
    pub const DEEP: Dial = percent("deep", "Snow depth", 0.0, 42.0, 80.0);
    pub const WIND: Dial = percent("wind", "Wind", -100.0, 0.0, 100.0);
    pub const ALL: &[Dial] = &[FLAKES, SIZE, DEEP, WIND];
}
pub mod aurora_curtains {
    use crate::dial::{Dial, percent};

    pub const HEIGHT: Dial = percent("height", "Curtain height", 50.0, 100.0, 160.0);
    pub const HEM: Dial = percent("hem", "Hangs down to", 40.0, 72.0, 95.0);
    pub const FOLDS: Dial = percent("folds", "Fold width", 50.0, 100.0, 200.0);
    pub const SWAY: Dial = percent("sway", "Sway", 0.0, 100.0, 200.0);
    pub const FAR: Dial = percent("far", "Second curtain", 0.0, 60.0, 100.0);
    pub const ALL: &[Dial] = &[HEIGHT, HEM, FOLDS, SWAY, FAR];
}
pub mod plankton {
    use crate::dial::{Dial, percent};

    pub const COUNT: Dial = percent("count", "Swimmers", 40.0, 100.0, 170.0);
    pub const WAKE: Dial = percent("wake", "Wake length", 40.0, 100.0, 150.0);
    pub const WIDTH: Dial = percent("width", "Wake width", 70.0, 100.0, 140.0);
    pub const ALL: &[Dial] = &[COUNT, WAKE, WIDTH];
}
pub mod dripping_goo {
    use crate::dial::{Dial, percent};

    pub const DRIPS: Dial = percent("drips", "Drips", 40.0, 100.0, 150.0);
    pub const SIZE: Dial = percent("size", "Drop size", 60.0, 100.0, 140.0);
    pub const STRETCH: Dial = percent("stretch", "Stretch", 50.0, 100.0, 150.0);
    pub const TOP: Dial = percent("top", "Goo on top", 50.0, 100.0, 200.0);
    pub const POOL: Dial = percent("pool", "Pool", 0.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[DRIPS, SIZE, STRETCH, TOP, POOL];
}
pub mod jelly {
    use crate::dial::{Dial, percent};

    pub const SIZE: Dial = percent("size", "Size", 70.0, 100.0, 130.0);
    pub const LEAP: Dial = percent("leap", "Leap height", 40.0, 100.0, 120.0);
    pub const SIT: Dial = percent("sit", "Rest on ground", 40.0, 100.0, 300.0);
    pub const WOBBLE: Dial = percent("wobble", "Wobble", 30.0, 100.0, 120.0);
    pub const ALL: &[Dial] = &[SIZE, LEAP, SIT, WOBBLE];
}
pub mod slime_cells {
    use crate::dial::{Dial, percent};

    pub const CELLS: Dial = percent("cells", "Cells", 50.0, 100.0, 160.0);
    pub const GAP: Dial = percent("gap", "Gap between", 50.0, 100.0, 180.0);
    pub const GROW: Dial = percent("grow", "Growth", 30.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[CELLS, GAP, GROW];
}
pub mod ink_in_water {
    use crate::dial::{Dial, percent};

    pub const DROPS: Dial = percent("drops", "Drops", 50.0, 100.0, 160.0);
    pub const SIZE: Dial = percent("size", "Spread", 60.0, 100.0, 150.0);
    pub const CURL: Dial = percent("curl", "Curl", 0.0, 100.0, 220.0);
    pub const ALL: &[Dial] = &[DROPS, SIZE, CURL];
}
pub mod oil_slick {
    use crate::dial::{Dial, percent};

    pub const BANDS: Dial = percent("bands", "Band width", 60.0, 100.0, 200.0);
    pub const BEND: Dial = percent("bend", "Bends", 0.0, 100.0, 180.0);
    pub const DARK: Dial = percent("dark", "Dark film", 0.0, 100.0, 150.0);
    pub const ALL: &[Dial] = &[BANDS, BEND, DARK];
}
pub mod vortex {
    use crate::dial::{Dial, count, keys, percent};

    pub const ARMS: Dial = count("arms", "Arms", 1.0, 2.0, 3.0);
    pub const WIND: Dial = percent("wind", "Winding", 0.0, 100.0, 220.0);
    pub const HOLE: Dial = keys("hole", "Hole size", 0.4, 1.0, 2.5);
    pub const ALL: &[Dial] = &[ARMS, WIND, HOLE];
}
pub mod kaleidoscope {
    use crate::dial::{Dial, count, percent};

    pub const MIRRORS: Dial = count("mirrors", "Mirrors", 3.0, 6.0, 12.0);
    pub const SIZE: Dial = percent("size", "Shape size", 70.0, 100.0, 170.0);
    pub const BREATHE: Dial = percent("breathe", "In and out", 0.0, 100.0, 170.0);
    pub const DARK: Dial = percent("dark", "Dark between", 40.0, 100.0, 160.0);
    pub const ALL: &[Dial] = &[MIRRORS, SIZE, BREATHE, DARK];
}
pub mod fireflies {
    use crate::dial::{Dial, choice, keys, percent};

    pub const COUNT: Dial = percent("count", "Fireflies", 40.0, 100.0, 200.0);
    pub const SIZE: Dial = keys("size", "Glow size", 1.4, 1.8, 3.0);
    pub const BLINK: Dial = percent("blink", "Between blinks", 60.0, 100.0, 180.0);
    pub const CHORUS: Dial = choice("chorus", "All together", &["At times", "Never", "Always"]);
    pub const ALL: &[Dial] = &[COUNT, SIZE, BLINK, CHORUS];
}
pub mod snake {
    use crate::dial::{Dial, count, percent};

    pub const SHORT: Dial = count("short", "Start length", 2.0, 4.0, 12.0);
    pub const GROW: Dial = count("grow", "Growth", 1.0, 2.0, 6.0);
    pub const FULL: Dial = percent("full", "Longest", 25.0, 45.0, 70.0);
    pub const ALL: &[Dial] = &[SHORT, GROW, FULL];
}
