//! The HID interfaces of keyboards, and the one way to send light over them ([`bus`]).
//!
//! Whatever a brand does with a `led_core::HidBus`, these hold:
//!
//! 1. Only the exact USB ids listed in its `LightHid` are opened (`gate`).
//! 2. Only an interface whose usage page, usage and report lengths all match, and for each id only when there are as
//!    many such interfaces as boards of that id, one to a board (`gate`).
//! 3. A report has 200 ms, all of one turn 500 ms, cancelling 500 ms, and nothing waits without a limit. After a miss
//!    the link sends and reads no more, and the board is not opened again until it has been plugged in again (`link`,
//!    `transfer`).
//! 4. One writer in this process: an interface open for light is not opened a second time and not asked by
//!    `vendor_ask` (`claim`).
//!
//! Nothing here starts a thread or a timer, and nothing is opened while no listed board is there.
//!
//! The tests run against a stand-in bus. Only a real board can show that it has the interface its brand describes, that
//! Windows lets it be opened and takes its reports, that 200 and 500 ms are enough for it, also right after a system
//! sleep, and that a replug is seen as one (a later time of arrival). Whether a report does what the brand means it to
//! is the brand's to show.

// Only Windows opens interfaces so far.
#![cfg_attr(not(windows), allow(dead_code))]

pub(crate) mod claim;
mod gate;
#[cfg(windows)]
pub(crate) mod interface;
mod link;
#[cfg(windows)]
mod reports;
#[cfg(test)]
mod tests;
#[cfg(windows)]
pub(crate) mod transfer;
#[cfg(windows)]
mod windows;

use led_core::HidBus;

/// The boards of this PC.
#[cfg(windows)]
pub fn bus() -> &'static dyn HidBus {
    static BUS: std::sync::LazyLock<gate::Gate<windows::System>> =
        std::sync::LazyLock::new(|| gate::Gate::new(windows::System));
    &*BUS
}

#[cfg(not(windows))]
pub fn bus() -> &'static dyn HidBus {
    struct Unported;
    impl HidBus for Unported {
        fn boards(&self, _: &led_core::LightHid) -> std::io::Result<Vec<led_core::HidBoard>> {
            crate::unsupported()
        }

        fn still_there(
            &self,
            _: &led_core::LightHid,
            _: &led_core::HidBoard,
        ) -> std::io::Result<bool> {
            crate::unsupported()
        }

        fn open(
            &self,
            _: &led_core::LightHid,
            _: &led_core::HidBoard,
        ) -> std::io::Result<led_core::HidAsking> {
            crate::unsupported()
        }
    }
    &Unported
}
