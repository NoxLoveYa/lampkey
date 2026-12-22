//! Looks: what is on the keyboard, unsaved changes and the preset in use (`docs/DESIGN.md` 5.2), with no window.
//! [`Session`] holds the state: daemon replies, user actions and the clock go in, [`Out`] comes out. The daemon sees
//! only the requests it already has; disk access sits in [`drafts`] and [`in_use`].

pub mod drafts;
pub mod in_use;
pub mod session;

pub use session::{Notice, OnKeyboard, Out, Session, Tag};

use led_core::Profile;

/// Whether two profiles light the same: everything but the id and the name.
pub(crate) fn same_light(a: &Profile, b: &Profile) -> bool {
    a.layers == b.layers && a.fps == b.fps && a.brightness == b.brightness
}
