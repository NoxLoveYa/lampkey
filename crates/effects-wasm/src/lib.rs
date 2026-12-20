//! The `effects` crate as a WebAssembly module, so the project site animates presets with the
//! code the app runs. `preview` is the safe Rust API (and what the tests cover); `abi` is the
//! raw C interface `site/js/engine.js` calls.

mod abi;
pub mod preview;

pub use preview::{Preview, parse_layout, parse_preset};
