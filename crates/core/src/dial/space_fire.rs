//! The settings of the space and fire scenes (`docs/EFFECT-SETTINGS.md` 5.2).

pub mod nebula {
    use crate::dial::{Dial, percent};

    pub const SIZE: Dial = percent("size", "Cloud size", 50.0, 100.0, 200.0);
    pub const COVER: Dial = percent("cover", "Cloud cover", 30.0, 50.0, 80.0);
    pub const DRIFT: Dial = percent("drift", "Drift", 0.0, 100.0, 300.0);
    pub const CHURN: Dial = percent("churn", "Change of shape", 0.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[SIZE, COVER, DRIFT, CHURN];
}
pub mod star_field {
    use crate::dial::{Dial, percent};

    pub const STARS: Dial = percent("stars", "Stars", 50.0, 100.0, 170.0);
    pub const TRAIL: Dial = percent("trail", "Trails", 0.0, 100.0, 300.0);
    pub const SURGE: Dial = percent("surge", "Surges", 0.0, 100.0, 125.0);
    pub const ALL: &[Dial] = &[STARS, TRAIL, SURGE];
}
pub mod night_sky {
    use crate::dial::{Dial, percent};

    pub const STARS: Dial = percent("stars", "Stars", 40.0, 100.0, 250.0);
    pub const SIZE: Dial = percent("size", "Star size", 70.0, 100.0, 150.0);
    pub const FALLING: Dial = percent("falling", "Shooting stars", 0.0, 100.0, 400.0);
    pub const TWINKLE: Dial = percent("twinkle", "Twinkle", 0.0, 60.0, 100.0);
    pub const ALL: &[Dial] = &[STARS, SIZE, FALLING, TWINKLE];
}
pub mod galaxy {
    use crate::dial::{Dial, choice, count, keys, percent};

    pub const ARMS: Dial = count("arms", "Arms", 1.0, 2.0, 4.0);
    pub const WIND: Dial = percent("wind", "Winding", 40.0, 100.0, 180.0);
    pub const CORE: Dial = keys("core", "Core size", 1.0, 2.6, 4.0);
    pub const TURN: Dial = choice("turn", "Turns", &["Right", "Left"]);
    pub const ALL: &[Dial] = &[ARMS, WIND, CORE, TURN];
}
pub mod black_hole {
    use crate::dial::{Dial, count, percent};

    pub const RING: Dial = percent("ring", "Ring size", 60.0, 100.0, 140.0);
    pub const WIDTH: Dial = percent("width", "Ring width", 50.0, 100.0, 200.0);
    pub const FALLING: Dial = count("falling", "Falling light", 0.0, 6.0, 10.0);
    pub const LEAN: Dial = percent("lean", "Lean", 0.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[RING, WIDTH, FALLING, LEAN];
}
pub mod pulsar {
    use crate::dial::{Dial, count, percent};

    pub const BEAMS: Dial = count("beams", "Beams", 1.0, 2.0, 3.0);
    pub const WIDTH: Dial = percent("width", "Beam width", 50.0, 100.0, 250.0);
    pub const AFTER: Dial = percent("after", "Afterglow", 0.0, 100.0, 250.0);
    pub const CORE: Dial = percent("core", "Core size", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[BEAMS, WIDTH, AFTER, CORE];
}
pub mod meteor_shower {
    use crate::dial::{Dial, keys, percent};

    pub const COUNT: Dial = percent("count", "Meteors", 50.0, 100.0, 250.0);
    pub const TAIL: Dial = keys("tail", "Tail", 3.0, 8.0, 14.0);
    pub const SLANT: Dial = percent("slant", "Slant", 0.0, 100.0, 150.0);
    pub const ALL: &[Dial] = &[COUNT, TAIL, SLANT];
}
pub mod comet {
    use crate::dial::{Dial, keys, percent};

    pub const SIZE: Dial = keys("size", "Head size", 1.0, 1.7, 3.0);
    pub const TAIL: Dial = percent("tail", "Tail length", 40.0, 100.0, 200.0);
    pub const DUST: Dial = percent("dust", "Dust", 0.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[SIZE, TAIL, DUST];
}
pub mod solar_wind {
    use crate::dial::{Dial, keys, percent};

    pub const SUN: Dial = keys("sun", "Sun size", 0.0, 2.7, 5.0);
    pub const GUST: Dial = percent("gust", "Gust length", 50.0, 100.0, 200.0);
    pub const DARK: Dial = percent("dark", "Dark between", 40.0, 100.0, 150.0);
    pub const ALL: &[Dial] = &[SUN, GUST, DARK];
}
pub mod fire {
    use crate::dial::{Dial, percent};

    pub const HEIGHT: Dial = percent("height", "Flame height", 40.0, 100.0, 180.0);
    pub const WIDTH: Dial = percent("width", "Flame width", 60.0, 100.0, 200.0);
    pub const SWAY: Dial = percent("sway", "Sway", 0.0, 100.0, 250.0);
    pub const FLARE: Dial = percent("flare", "Flare-ups", 0.0, 100.0, 150.0);
    pub const ALL: &[Dial] = &[HEIGHT, WIDTH, SWAY, FLARE];
}
pub mod embers {
    use crate::dial::{Dial, keys, percent};

    pub const BED: Dial = keys("bed", "Coal bed", 0.5, 1.9, 4.0);
    pub const COLD: Dial = percent("cold", "Glow of the bed", 0.0, 25.0, 60.0);
    pub const SPARKS: Dial = percent("sparks", "Sparks", 0.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[BED, COLD, SPARKS];
}
pub mod lava_lamp {
    use crate::dial::{Dial, percent};

    pub const BLOBS: Dial = percent("blobs", "Blobs", 50.0, 100.0, 170.0);
    pub const SIZE: Dial = percent("size", "Blob size", 60.0, 100.0, 150.0);
    pub const LAZY: Dial = percent("lazy", "Uneven pace", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[BLOBS, SIZE, LAZY];
}
pub mod candles {
    use crate::dial::{Dial, percent};

    pub const COUNT: Dial = percent("count", "Candles", 40.0, 100.0, 170.0);
    pub const HEIGHT: Dial = percent("height", "Flame height", 60.0, 100.0, 125.0);
    pub const FLICKER: Dial = percent("flicker", "Flicker", 0.0, 100.0, 150.0);
    pub const DRAUGHT: Dial = percent("draught", "Draught", 0.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[COUNT, HEIGHT, FLICKER, DRAUGHT];
}
pub mod plasma_storm {
    use crate::dial::{Dial, percent};

    pub const HOLD: Dial = percent("hold", "Between strikes", 60.0, 100.0, 300.0);
    pub const JAG: Dial = percent("jag", "Zigzag", 30.0, 100.0, 200.0);
    pub const HALO: Dial = percent("halo", "Glow", 0.0, 100.0, 200.0);
    pub const FORK: Dial = percent("fork", "Forks", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[HOLD, JAG, HALO, FORK];
}
