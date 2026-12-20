//! Wooting provider: loads the Wooting RGB SDK DLL at run time and implements `led_core::Provider`.

mod buffer;
mod dither;
mod dll;
mod ffi;
pub mod models;
mod provider;
mod resolve;

pub use dll::{DLL_ENV, DLL_NAME, PINNED_DLL_SHA256, SDK_VERSION, default_dll_path};
pub use provider::{WootingProvider, factory};
