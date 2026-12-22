//! The scenes: one file each in `ambient/` or `reactive/`, over the helpers here. `README.md` says how to
//! add one.

mod ambient;
mod canvas;
mod field;
mod guard;
mod laps;
mod lights;
mod noise;
mod presses;
mod reactive;
mod space;
mod stepper;
#[cfg(test)]
mod tests;
mod tone;
mod touches;

// shortcut: `ambient/star_field.rs` still names this module so; drop the alias once it imports `lights`.
use lights as amb_a_shared;

use led_core::{Direction, Rgb, Scene};

use self::guard::Guard;
pub(crate) use self::guard::Limiters;
use crate::Effect;

/// A fresh instance of `scene`.
pub(crate) fn build(
    scene: Scene,
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
) -> Box<dyn Effect> {
    let effect: Box<dyn Effect> = match scene {
        // Ambient.
        Scene::Nebula => Box::new(ambient::Nebula::new(colors, speed, direction)),
        // Space and fire.
        Scene::StarField => Box::new(ambient::StarField::new(colors, speed, direction)),
        Scene::NightSky => Box::new(ambient::NightSky::new(colors, speed, direction)),
        Scene::Galaxy => Box::new(ambient::Galaxy::new(colors, speed, direction)),
        Scene::BlackHole => Box::new(ambient::BlackHole::new(colors, speed, direction)),
        Scene::Pulsar => Box::new(ambient::Pulsar::new(colors, speed, direction)),
        Scene::MeteorShower => Box::new(ambient::MeteorShower::new(colors, speed, direction)),
        Scene::Comet => Box::new(ambient::Comet::new(colors, speed, direction)),
        Scene::SolarWind => Box::new(ambient::SolarWind::new(colors, speed, direction)),
        Scene::Fire => Box::new(ambient::Fire::new(colors, speed, direction)),
        Scene::Embers => Box::new(ambient::Embers::new(colors, speed, direction)),
        Scene::LavaLamp => Box::new(ambient::LavaLamp::new(colors, speed, direction)),
        Scene::Candles => Box::new(ambient::Candles::new(colors, speed, direction)),
        Scene::PlasmaStorm => Box::new(ambient::PlasmaStorm::new(colors, speed, direction)),

        // Water, goo and patterns.
        Scene::PoolLight => Box::new(ambient::PoolLight::new(colors, speed, direction)),
        Scene::Tide => Box::new(ambient::Tide::new(colors, speed, direction)),
        Scene::Rain => Box::new(ambient::Rain::new(colors, speed, direction)),
        Scene::Snowfall => Box::new(ambient::Snowfall::new(colors, speed, direction)),
        Scene::AuroraCurtains => Box::new(ambient::AuroraCurtains::new(colors, speed, direction)),
        Scene::Plankton => Box::new(ambient::Plankton::new(colors, speed, direction)),
        Scene::DrippingGoo => Box::new(ambient::DrippingGoo::new(colors, speed, direction)),
        Scene::Jelly => Box::new(ambient::Jelly::new(colors, speed, direction)),
        Scene::SlimeCells => Box::new(ambient::SlimeCells::new(colors, speed, direction)),
        Scene::InkInWater => Box::new(ambient::InkInWater::new(colors, speed, direction)),
        Scene::OilSlick => Box::new(ambient::OilSlick::new(colors, speed, direction)),
        Scene::Vortex => Box::new(ambient::Vortex::new(colors, speed, direction)),
        Scene::Kaleidoscope => Box::new(ambient::Kaleidoscope::new(colors, speed, direction)),
        Scene::Fireflies => Box::new(ambient::Fireflies::new(colors, speed, direction)),
        Scene::Snake => Box::new(ambient::Snake::new(colors, speed, direction)),

        // Reactive.
        Scene::WaterDrop => Box::new(reactive::WaterDrop::new(colors, speed, direction)),
        // Liquid and slow.
        Scene::JellyPoke => Box::new(reactive::JellyPoke::new(colors, speed, direction)),
        Scene::StickyGoo => Box::new(reactive::StickyGoo::new(colors, speed, direction)),
        Scene::InkBloom => Box::new(reactive::InkBloom::new(colors, speed, direction)),
        Scene::PaintSplat => Box::new(reactive::PaintSplat::new(colors, speed, direction)),
        Scene::BubbleBlower => Box::new(reactive::BubbleBlower::new(colors, speed, direction)),
        Scene::FrostCrystals => Box::new(reactive::FrostCrystals::new(colors, speed, direction)),
        Scene::Vines => Box::new(reactive::Vines::new(colors, speed, direction)),
        Scene::TypingHeat => Box::new(reactive::TypingHeat::new(colors, speed, direction)),
        Scene::FireflySwarm => Box::new(reactive::FireflySwarm::new(colors, speed, direction)),
        Scene::Footprints => Box::new(reactive::Footprints::new(colors, speed, direction)),
        Scene::TidalPull => Box::new(reactive::TidalPull::new(colors, speed, direction)),
        // Space and energy.
        Scene::Supernova => Box::new(reactive::Supernova::new(colors, speed, direction)),
        Scene::GravityWell => Box::new(reactive::GravityWell::new(colors, speed, direction)),
        Scene::Constellation => Box::new(reactive::Constellation::new(colors, speed, direction)),
        Scene::Warp => Box::new(reactive::Warp::new(colors, speed, direction)),
        Scene::MeteorStrike => Box::new(reactive::MeteorStrike::new(colors, speed, direction)),
        Scene::Fireworks => Box::new(reactive::Fireworks::new(colors, speed, direction)),
        Scene::Sparks => Box::new(reactive::Sparks::new(colors, speed, direction)),
        Scene::Lightning => Box::new(reactive::Lightning::new(colors, speed, direction)),
        Scene::Shockwave => Box::new(reactive::Shockwave::new(colors, speed, direction)),
        Scene::Portal => Box::new(reactive::Portal::new(colors, speed, direction)),
        Scene::Dominoes => Box::new(reactive::Dominoes::new(colors, speed, direction)),
        Scene::Echo => Box::new(reactive::Echo::new(colors, speed, direction)),
        // End of the reactive scenes.
    };
    if scene.needs_input() {
        Box::new(Guard::new(effect, speed))
    } else {
        effect
    }
}
