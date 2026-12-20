//! One file per effect. `static_color` is the reference implementation of the trait; the others are
//! stubs (black, `Next::Static`) until the effects session fills them in.

mod breathing;
mod fade;
mod paint;
mod ripple;
mod spectrum;
mod static_color;
mod wave;

pub(crate) use breathing::Breathing;
pub(crate) use fade::Fade;
pub(crate) use paint::Paint;
pub(crate) use ripple::Ripple;
pub(crate) use spectrum::Spectrum;
pub(crate) use static_color::Static;
pub(crate) use wave::Wave;
