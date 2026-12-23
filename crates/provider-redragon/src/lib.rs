//! Live lighting of Redragon keyboards with a SinoWealth chip (USB 258A:0049).
//!
//! The vendor interface has three feature reports. Reports 5 and 6 read and write flash, and a wrong report 6 has
//! bricked boards of this family: nothing here can send them. Report 8 is the live light, and the only thing that is
//! sent is built by [`report::live`]. Several different keyboards share the USB id, so [`gate`] decides by what the
//! HID collection declares.

pub mod gate;
#[cfg(windows)]
pub mod hid;
pub mod report;
