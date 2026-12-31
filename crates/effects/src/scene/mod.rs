//! The scenes: one file each in `ambient/` or `reactive/`, over the helpers here. `README.md` says how to
//! add one.

mod ambient;
mod canvas;
mod field;
mod guard;
mod laps;
mod lights;
mod noise;
mod paint;
mod reactive;
mod space;
mod stepper;
#[cfg(test)]
mod tests;
mod tone;
mod touches;

use led_core::Scene;

use self::guard::Guard;
pub(crate) use self::space::key_pos;
use crate::{Effect, Params};

/// A fresh instance of `scene`.
pub(crate) fn build(scene: Scene, p: Params) -> Box<dyn Effect> {
    let first = tone::gradient::open(&p.colors, 0.0);
    let second = p.colors.get(1).copied();
    let speed = p.speed;
    let effect: Box<dyn Effect> = match scene {
        // Ambient.
        Scene::Nebula => Box::new(ambient::Nebula::new(p)),
        // Space and fire.
        Scene::StarField => Box::new(ambient::StarField::new(p)),
        Scene::NightSky => Box::new(ambient::NightSky::new(p)),
        Scene::Galaxy => Box::new(ambient::Galaxy::new(p)),
        Scene::BlackHole => Box::new(ambient::BlackHole::new(p)),
        Scene::Pulsar => Box::new(ambient::Pulsar::new(p)),
        Scene::MeteorShower => Box::new(ambient::MeteorShower::new(p)),
        Scene::Comet => Box::new(ambient::Comet::new(p)),
        Scene::SolarWind => Box::new(ambient::SolarWind::new(p)),
        Scene::Fire => Box::new(ambient::Fire::new(p)),
        Scene::Embers => Box::new(ambient::Embers::new(p)),
        Scene::LavaLamp => Box::new(ambient::LavaLamp::new(p)),
        Scene::Candles => Box::new(ambient::Candles::new(p)),
        Scene::PlasmaStorm => Box::new(ambient::PlasmaStorm::new(p)),

        // Water, goo and patterns.
        Scene::PoolLight => Box::new(ambient::PoolLight::new(p)),
        Scene::Tide => Box::new(ambient::Tide::new(p)),
        Scene::Rain => Box::new(ambient::Rain::new(p)),
        Scene::Snowfall => Box::new(ambient::Snowfall::new(p)),
        Scene::AuroraCurtains => Box::new(ambient::AuroraCurtains::new(p)),
        Scene::Plankton => Box::new(ambient::Plankton::new(p)),
        Scene::DrippingGoo => Box::new(ambient::DrippingGoo::new(p)),
        Scene::Jelly => Box::new(ambient::Jelly::new(p)),
        Scene::SlimeCells => Box::new(ambient::SlimeCells::new(p)),
        Scene::InkInWater => Box::new(ambient::InkInWater::new(p)),
        Scene::OilSlick => Box::new(ambient::OilSlick::new(p)),
        Scene::Vortex => Box::new(ambient::Vortex::new(p)),
        Scene::Kaleidoscope => Box::new(ambient::Kaleidoscope::new(p)),
        Scene::Fireflies => Box::new(ambient::Fireflies::new(p)),
        Scene::Snake => Box::new(ambient::Snake::new(p)),
        // Grounds: sand, stone, cloth and sky.
        Scene::Dunes => Box::new(ambient::Dunes::new(p)),
        Scene::Marble => Box::new(ambient::Marble::new(p)),
        Scene::Weave => Box::new(ambient::Weave::new(p)),
        Scene::Daybreak => Box::new(ambient::Daybreak::new(p)),
        // Bodies that move over any base.
        Scene::SilkRibbon => Box::new(ambient::SilkRibbon::new(p)),
        Scene::Koi => Box::new(ambient::Koi::new(p)),
        Scene::Butterflies => Box::new(ambient::Butterflies::new(p)),
        Scene::Pendulum => Box::new(ambient::Pendulum::new(p)),
        Scene::Eclipse => Box::new(ambient::Eclipse::new(p)),
        Scene::Searchlights => Box::new(ambient::Searchlights::new(p)),
        Scene::Equaliser => Box::new(ambient::Equaliser::new(p)),
        Scene::NightTrain => Box::new(ambient::NightTrain::new(p)),

        // Reactive.
        Scene::WaterDrop => Box::new(reactive::WaterDrop::new(p)),
        // Liquid and slow.
        Scene::JellyPoke => Box::new(reactive::JellyPoke::new(p)),
        Scene::StickyGoo => Box::new(reactive::StickyGoo::new(p)),
        Scene::InkBloom => Box::new(reactive::InkBloom::new(p)),
        Scene::PaintSplat => Box::new(reactive::PaintSplat::new(p)),
        Scene::BubbleBlower => Box::new(reactive::BubbleBlower::new(p)),
        Scene::FrostCrystals => Box::new(reactive::FrostCrystals::new(p)),
        Scene::Vines => Box::new(reactive::Vines::new(p)),
        Scene::TypingHeat => Box::new(reactive::TypingHeat::new(p)),
        Scene::FireflySwarm => Box::new(reactive::FireflySwarm::new(p)),
        Scene::Footprints => Box::new(reactive::Footprints::new(p)),
        Scene::TidalPull => Box::new(reactive::TidalPull::new(p)),
        // Space and energy.
        Scene::Supernova => Box::new(reactive::Supernova::new(p)),
        Scene::GravityWell => Box::new(reactive::GravityWell::new(p)),
        Scene::Constellation => Box::new(reactive::Constellation::new(p)),
        Scene::Warp => Box::new(reactive::Warp::new(p)),
        Scene::MeteorStrike => Box::new(reactive::MeteorStrike::new(p)),
        Scene::Fireworks => Box::new(reactive::Fireworks::new(p)),
        Scene::Sparks => Box::new(reactive::Sparks::new(p)),
        Scene::Lightning => Box::new(reactive::Lightning::new(p)),
        Scene::Shockwave => Box::new(reactive::Shockwave::new(p)),
        Scene::Portal => Box::new(reactive::Portal::new(p)),
        Scene::Dominoes => Box::new(reactive::Dominoes::new(p)),
        Scene::Echo => Box::new(reactive::Echo::new(p)),
        Scene::Zip => Box::new(reactive::Zip::new(p)),
        Scene::FallingBlocks => Box::new(reactive::FallingBlocks::new(p)),
        Scene::PaperFan => Box::new(reactive::PaperFan::new(p)),
        Scene::TugOfWar => Box::new(reactive::TugOfWar::new(p)),
        // End of the reactive scenes.
    };
    if scene.needs_input() {
        Box::new(Guard::new(effect, speed, first, second))
    } else {
        effect
    }
}
