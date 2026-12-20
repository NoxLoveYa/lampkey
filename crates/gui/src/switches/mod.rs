//! Switch colour correction on the Devices screen (`docs/SWITCHES.md` §4.3, §6): the list the picker shows, the
//! user's own switches on disk, the text of a board's switch line and the per-key overrides. Plain data and
//! files, so the rules are tested without a window; `app/switches.rs` puts them on screen.
//!
//! | Module | What |
//! |---|---|
//! | [`builtin`] | the built-in list |
//! | [`lists`] | the picker's entries: filter, groups, status |
//! | [`yours`] | `%APPDATA%\led-setter\switches\`: the user's own files, import |
//! | [`line`] | what a board's row says about its switch |
//! | [`assign`] | building the `SwitchSetting` a pick or a per-key choice sends |

pub mod assign;
pub mod builtin;
pub mod line;
pub mod lists;
pub mod yours;
