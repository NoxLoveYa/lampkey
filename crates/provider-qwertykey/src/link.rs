//! The HID layer as the rest of the crate sees it: the real one is `hid`, the stand-in `fake`.

use std::{io, time::Duration};

use crate::{
    gate::Collection,
    packet::{REPORT_LEN, Report},
};

/// Where a collection is. It can hold a serial number, so it has no `Debug` or `Display` and never leaves the crate.
#[derive(Clone, PartialEq, Eq)]
pub struct Location(pub(crate) Vec<u16>);

pub struct Found {
    pub collection: Collection,
    pub at: Location,
}

pub trait Bus: Send {
    /// Every HID collection of the vendor id, without sending anything.
    fn list(&mut self) -> io::Result<Vec<Found>>;

    /// Opens a collection for reports. Refuses every collection `gate::check` refuses.
    fn open(&mut self, found: &Found) -> io::Result<Box<dyn Port>>;
}

pub trait Port: Send {
    /// The only way to send anything to a keyboard.
    fn write(&mut self, report: &Report, timeout: Duration) -> io::Result<()>;

    /// The next input report, id first; `false` when none came in time.
    fn read(&mut self, into: &mut [u8; REPORT_LEN], timeout: Duration) -> io::Result<bool>;

    /// Drops the input reports that are waiting.
    fn flush(&mut self);
}
