//! The settings of the water and pattern scenes (`docs/EFFECT-SETTINGS.md` 5.3).

pub mod pool_light {
    pub const ALL: &[crate::dial::Dial] = &[];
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
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod snowfall {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod aurora_curtains {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod plankton {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod dripping_goo {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod jelly {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod slime_cells {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod ink_in_water {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod oil_slick {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod vortex {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod kaleidoscope {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod fireflies {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod snake {
    pub const ALL: &[crate::dial::Dial] = &[];
}
