//! The HID interface of a vendor's boards: which boards may be sent anything on it, and how it is asked.

use std::io;

/// A HID interface of a vendor that answers questions.
pub trait HidPort {
    /// Sends `question` as a feature report (the report id in front) and gives the first input report, as `ReadFile`
    /// returns it, that `is_answer` takes. Other programs' answers arrive too: `is_answer` must tell them apart.
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>>;
}

/// Where a vendor's boards take questions, and the only boards that are ever sent one.
#[derive(Debug, Clone, Copy)]
pub struct VendorHid {
    /// Usage page and usage of the interface's top-level collection.
    pub usage_page: u16,
    pub usage: u16,
    /// The lengths of its reports as Windows counts them, the report id included.
    pub input_report: u16,
    pub feature_report: u16,
    pub boards: &'static [AppId],
}

/// A USB id `(vid, pid)` that a board has while it runs its application, never while its firmware is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppId {
    pub usb: (u16, u16),
    /// The id of the model (`DeviceInfo::usb`), the same in every mode of a board.
    pub model: (u16, u16),
}

impl VendorHid {
    /// Every id of the boards of the model that `usb` names (the model's own id, or one of its boards'). None: nothing
    /// may be sent to what `usb` names.
    pub fn ids_of(&self, usb: (u16, u16)) -> Vec<(u16, u16)> {
        let listed = self.boards.iter().find(|b| b.usb == usb);
        let model = listed.map_or(usb, |b| b.model);
        let of_model = self.boards.iter().filter(|b| b.model == model);
        of_model.map(|b| b.usb).collect()
    }
}
