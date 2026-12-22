//! Scenes that move by themselves.

mod nebula;
pub(super) use nebula::Nebula;

// Ambient A: space and fire.

// Ambient B: water, goo and patterns.
mod pool_light;
pub(super) use pool_light::PoolLight;
mod tide;
pub(super) use tide::Tide;
mod rain;
pub(super) use rain::Rain;
mod snowfall;
pub(super) use snowfall::Snowfall;
mod aurora_curtains;
pub(super) use aurora_curtains::AuroraCurtains;
mod plankton;
pub(super) use plankton::Plankton;
mod dripping_goo;
pub(super) use dripping_goo::DrippingGoo;
mod jelly;
pub(super) use jelly::Jelly;
mod slime_cells;
pub(super) use slime_cells::SlimeCells;
mod ink_in_water;
pub(super) use ink_in_water::InkInWater;
mod oil_slick;
pub(super) use oil_slick::OilSlick;
mod vortex;
pub(super) use vortex::Vortex;
mod kaleidoscope;
pub(super) use kaleidoscope::Kaleidoscope;
mod fireflies;
pub(super) use fireflies::Fireflies;
mod snake;
pub(super) use snake::Snake;

// End of the ambient scenes.
