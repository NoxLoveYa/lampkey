//! QwertyKey provider: the QK61 HE Phantom White, driven over HID with no vendor library. What is known about its
//! protocol, and from where, is in the crate README.

mod board;
#[cfg(any(test, debug_assertions))]
pub mod fake;
mod gate;
mod hid;
mod layout;
mod link;
mod packet;
mod provider;
mod slots;
mod test_board;
mod trace;

pub use layout::{LAYOUT_ID, load_layout_or_generic};
pub use provider::{QwertyKeyProvider, factory};
