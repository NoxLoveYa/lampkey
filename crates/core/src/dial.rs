//! The settings an effect has of its own, beside colours, speed, direction and brightness
//! (`docs/EFFECT-SETTINGS.md`). The screens say *settings*; code says *dial*, because `Settings` is the app's own.
//! Each effect declares its dials in a module of its name, in the file of its block; [`EffectKind::dials`] lists them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{effect::EffectKind, scene::Scene};

mod bodies;
mod grounds;
mod plain;
mod reactive_energy;
mod reactive_slow;
mod shapes;
mod space_fire;
mod stage;
mod water_patterns;

pub use bodies::*;
pub use grounds::*;
pub use plain::*;
pub use reactive_energy::*;
pub use reactive_slow::*;
pub use shapes::*;
pub use space_fire::*;
pub use stage::*;
pub use water_patterns::*;

/// What a value counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    /// Of 100. With a default of 100 it is a share of the usual.
    Percent,
    /// Real seconds, at any speed: the effect multiplies them by the speed.
    Seconds,
    /// Key widths.
    Keys,
    /// A whole number of things.
    Count,
    /// The position in this list of names. The first is the default; names are only ever added at the end.
    Choice(&'static [&'static str]),
}

/// One setting of one effect. Once released, its id, meaning, default and range are permanent: files leave defaults
/// out. The range may only grow, with a new schema number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dial {
    /// The name in files.
    pub id: &'static str,
    /// The name on screen, at most 16 characters.
    pub label: &'static str,
    pub unit: Unit,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
    /// Stays at least this far above that dial of the same effect.
    pub above: Option<(&'static str, f32)>,
}

impl Dial {
    /// The same dial, kept `gap` above the dial `id` of the same effect.
    pub const fn above(mut self, id: &'static str, gap: f32) -> Self {
        self.above = Some((id, gap));
        self
    }

    /// The same dial with a step of its own.
    pub const fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// The values that show what the dial does: the ends that are not its default, or every other choice.
    pub fn others(&self) -> Vec<f32> {
        let all = match self.unit {
            Unit::Choice(names) => (0..names.len()).map(|i| i as f32).collect(),
            _ => vec![self.min, self.max],
        };
        all.into_iter().filter(|&v| v != self.default).collect()
    }

    /// The value on a step, inside the range.
    fn snap(&self, value: f32) -> f32 {
        let steps = ((value.clamp(self.min, self.max) - self.min) / self.step).round();
        rounded(self.min + steps * self.step).min(self.max)
    }
}

/// To three decimals, so a value made of steps is the number one would type.
fn rounded(value: f32) -> f32 {
    (value * 1000.0).round() / 1000.0
}

const fn dial(
    id: &'static str,
    label: &'static str,
    unit: Unit,
    [min, default, max]: [f32; 3],
    step: f32,
) -> Dial {
    Dial {
        id,
        label,
        unit,
        min,
        max,
        step,
        default,
        above: None,
    }
}

/// In steps of 5 when all three numbers are multiples of 5, else of 1.
pub const fn percent(
    id: &'static str,
    label: &'static str,
    min: f32,
    default: f32,
    max: f32,
) -> Dial {
    let fives = min % 5.0 == 0.0 && default % 5.0 == 0.0 && max % 5.0 == 0.0;
    let step = if fives { 5.0 } else { 1.0 };
    dial(id, label, Unit::Percent, [min, default, max], step)
}

/// A pause that is not there by default: 0 to `max` seconds.
pub const fn seconds(id: &'static str, label: &'static str, max: f32) -> Dial {
    dial(id, label, Unit::Seconds, [0.0, 0.0, max], 0.5)
}

pub const fn keys(id: &'static str, label: &'static str, min: f32, default: f32, max: f32) -> Dial {
    dial(id, label, Unit::Keys, [min, default, max], 0.1)
}

pub const fn count(
    id: &'static str,
    label: &'static str,
    min: f32,
    default: f32,
    max: f32,
) -> Dial {
    dial(id, label, Unit::Count, [min, default, max], 1.0)
}

/// One of `names`, the first by default. On / off is a choice of two.
pub const fn choice(id: &'static str, label: &'static str, names: &'static [&'static str]) -> Dial {
    let last = (names.len() - 1) as f32;
    dial(id, label, Unit::Choice(names), [0.0, 0.0, last], 1.0)
}

/// The values of an effect that differ from their default. JSON: `{ "rest_low": 3.0 }`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dials(BTreeMap<String, f32>);

impl Dials {
    /// True when every dial is at its default.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `id` has a value of its own here.
    pub fn has(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    /// The value, or the default.
    pub fn get(&self, dial: &Dial) -> f32 {
        self.0.get(dial.id).copied().unwrap_or(dial.default)
    }

    /// [`get`](Self::get) divided by 100, for percent.
    pub fn part(&self, dial: &Dial) -> f32 {
        self.get(dial) / 100.0
    }

    /// What the screen does: clamps to the range, snaps to a step, pushes the other dial of a pair along and drops a
    /// default. `all` is [`EffectKind::dials`]; an id that is not there does nothing.
    pub fn set(&mut self, all: &[Dial], id: &str, value: f32) {
        let Some(dial) = all.iter().find(|d| d.id == id) else {
            return;
        };
        if value.is_nan() {
            return;
        }
        let value = dial.snap(value);
        // A declared pair can always be pushed apart, so the pushed one stays in its range.
        if let Some((low, gap)) = dial.above
            && let Some(low) = all.iter().find(|d| d.id == low)
            && self.get(low) > value - gap
        {
            self.put(low, rounded(value - gap));
        }
        for high in all {
            if let Some((low, gap)) = high.above
                && low == dial.id
                && self.get(high) < value + gap
            {
                self.put(high, rounded(value + gap));
            }
        }
        self.put(dial, value);
    }

    fn put(&mut self, dial: &Dial, value: f32) {
        if value == dial.default {
            self.0.remove(dial.id);
        } else {
            self.0.insert(dial.id.to_owned(), value);
        }
    }

    /// What a file must hold to: known ids, values in their range, whole where they count, pairs in order. A value
    /// off the step is fine.
    pub fn check(&self, all: &[Dial]) -> Result<(), DialError> {
        for (id, &value) in &self.0 {
            let dial = all
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| DialError::Unknown(id.clone()))?;
            if !(dial.min..=dial.max).contains(&value) {
                return Err(DialError::Range {
                    label: dial.label,
                    value,
                    min: dial.min,
                    max: dial.max,
                });
            }
            if matches!(dial.unit, Unit::Count | Unit::Choice(_)) && value.fract() != 0.0 {
                return Err(DialError::Fraction {
                    label: dial.label,
                    value,
                });
            }
        }
        for high in all {
            if let Some((low, gap)) = high.above
                && let Some(low) = all.iter().find(|d| d.id == low)
                && self.get(high) < self.get(low) + gap - 0.001
            {
                return Err(DialError::Crossed {
                    high: high.label,
                    low: low.label,
                    gap,
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum DialError {
    #[error("there is no setting {0:?}")]
    Unknown(String),
    #[error("{label} {value} must be between {min} and {max}")]
    Range {
        label: &'static str,
        value: f32,
        min: f32,
        max: f32,
    },
    #[error("{label} {value} must be a whole number")]
    Fraction { label: &'static str, value: f32 },
    #[error("{high} must be at least {gap} above {low}")]
    Crossed {
        high: &'static str,
        low: &'static str,
        gap: f32,
    },
}

impl EffectKind {
    /// The settings of its own, in the order the screen shows them.
    pub fn dials(self) -> &'static [Dial] {
        match self {
            EffectKind::Static => still::ALL,
            EffectKind::Paint => &[],
            EffectKind::Breathing => breathing::ALL,
            EffectKind::Wave => wave::ALL,
            EffectKind::Spectrum => spectrum::ALL,
            EffectKind::Ripple => ripple::ALL,
            EffectKind::Fade => fade::ALL,
            EffectKind::Scene(scene) => match scene {
                Scene::Nebula => nebula::ALL,
                Scene::StarField => star_field::ALL,
                Scene::NightSky => night_sky::ALL,
                Scene::Galaxy => galaxy::ALL,
                Scene::BlackHole => black_hole::ALL,
                Scene::Pulsar => pulsar::ALL,
                Scene::MeteorShower => meteor_shower::ALL,
                Scene::Comet => comet::ALL,
                Scene::SolarWind => solar_wind::ALL,
                Scene::Fire => fire::ALL,
                Scene::Embers => embers::ALL,
                Scene::LavaLamp => lava_lamp::ALL,
                Scene::Candles => candles::ALL,
                Scene::PlasmaStorm => plasma_storm::ALL,
                Scene::PoolLight => pool_light::ALL,
                Scene::Tide => tide::ALL,
                Scene::Rain => rain::ALL,
                Scene::Snowfall => snowfall::ALL,
                Scene::AuroraCurtains => aurora_curtains::ALL,
                Scene::Plankton => plankton::ALL,
                Scene::DrippingGoo => dripping_goo::ALL,
                Scene::Jelly => jelly::ALL,
                Scene::SlimeCells => slime_cells::ALL,
                Scene::InkInWater => ink_in_water::ALL,
                Scene::OilSlick => oil_slick::ALL,
                Scene::Vortex => vortex::ALL,
                Scene::Kaleidoscope => kaleidoscope::ALL,
                Scene::Fireflies => fireflies::ALL,
                Scene::Snake => snake::ALL,
                Scene::SilkRibbon => silk_ribbon::ALL,
                Scene::Koi => koi::ALL,
                Scene::Butterflies => butterflies::ALL,
                Scene::Pendulum => pendulum::ALL,
                Scene::Eclipse => eclipse::ALL,
                Scene::Searchlights => searchlights::ALL,
                Scene::Equaliser => equaliser::ALL,
                Scene::NightTrain => night_train::ALL,
                Scene::WaterDrop => water_drop::ALL,
                Scene::JellyPoke => jelly_poke::ALL,
                Scene::StickyGoo => sticky_goo::ALL,
                Scene::InkBloom => ink_bloom::ALL,
                Scene::PaintSplat => paint_splat::ALL,
                Scene::BubbleBlower => bubble_blower::ALL,
                Scene::FrostCrystals => frost_crystals::ALL,
                Scene::Vines => vines::ALL,
                Scene::TypingHeat => typing_heat::ALL,
                Scene::FireflySwarm => firefly_swarm::ALL,
                Scene::Footprints => footprints::ALL,
                Scene::TidalPull => tidal_pull::ALL,
                Scene::Supernova => supernova::ALL,
                Scene::GravityWell => gravity_well::ALL,
                Scene::Constellation => constellation::ALL,
                Scene::Warp => warp::ALL,
                Scene::MeteorStrike => meteor_strike::ALL,
                Scene::Fireworks => fireworks::ALL,
                Scene::Sparks => sparks::ALL,
                Scene::Lightning => lightning::ALL,
                Scene::Shockwave => shockwave::ALL,
                Scene::Portal => portal::ALL,
                Scene::Dominoes => dominoes::ALL,
                Scene::Echo => echo::ALL,
                Scene::Dunes => dunes::ALL,
                Scene::Marble => marble::ALL,
                Scene::Weave => weave::ALL,
                Scene::Daybreak => daybreak::ALL,
                Scene::Zip => zip::ALL,
                Scene::FallingBlocks => falling_blocks::ALL,
                Scene::PaperFan => paper_fan::ALL,
                Scene::TugOfWar => tug_of_war::ALL,
            },
        }
    }
}

#[cfg(test)]
mod tests;
