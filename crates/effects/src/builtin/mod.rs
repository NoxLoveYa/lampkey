//! One file per effect. `static_color` is the smallest reference implementation of the trait.
//! `gradient`, `key_light` and `timing` are what several effects share, scenes (`crate::scene`) included.

mod breathing;
mod fade;
pub(crate) mod gradient;
mod key_light;
mod paint;
mod ripple;
mod spectrum;
mod static_color;
mod timing;
mod wave;

pub(crate) use breathing::Breathing;
pub(crate) use fade::Fade;
pub(crate) use key_light::alpha;
pub(crate) use paint::Paint;
pub(crate) use ripple::Ripple;
pub(crate) use spectrum::Spectrum;
pub(crate) use static_color::Static;
pub(crate) use timing::next_frame;
pub(crate) use wave::Wave;
