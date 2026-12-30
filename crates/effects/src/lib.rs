//! Effect trait, built-in effects and the compositor. Pure computation: no clock, no I/O, so every
//! render is a function of the time it is given and tests can render at fixed times.
//!
//! Effect parameters and layers ([`led_core::EffectSpec`], [`led_core::Layer`]) live in `core`,
//! because profiles and IPC carry them; [`build`] turns a spec into an [`Effect`].

mod builtin;
mod compositor;
mod effect;
mod factory;
pub mod flash;
mod limiter;
mod scene;
#[cfg(test)]
mod testing;

pub use compositor::{Compositor, scale_brightness};
pub(crate) use effect::Params;
pub use effect::{Effect, FrameCtx, KeyGrid, Next, Rgba};
pub use factory::build;
