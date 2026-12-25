//! Which HID collection may be written to: the configuration collection of these keyboards and no other. The keyboard,
//! mouse and consumer collections of the same device are refused, and so is every other device.

use crate::packet::REPORT_LEN;

/// The vendor id of the chip maker (Artery), and the product ids the vendor's web app lists for its keyboards.
pub const VID: u16 = 0x2E3C;
pub const PIDS: [u16; 4] = [0xC365, 0xC366, 0xC367, 0xC368];
const USAGE_PAGE: u16 = 0xFF1B;
const USAGE: u16 = 0x91;

/// One HID collection as Windows describes it. It holds nothing that could name one unit of a keyboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Collection {
    pub vid: u16,
    pub pid: u16,
    /// `bcdDevice`.
    pub version: u16,
    /// Read for [`VID`] only.
    pub product: String,
    pub usage_page: u16,
    pub usage: u16,
    /// Length of the longest report of each kind, id included.
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Device,
    Usage,
    Size,
}

pub fn ours(c: &Collection) -> bool {
    c.vid == VID && PIDS.contains(&c.pid)
}

pub fn check(c: &Collection) -> Result<(), Refusal> {
    if !ours(c) {
        return Err(Refusal::Device);
    }
    if (c.usage_page, c.usage) != (USAGE_PAGE, USAGE) {
        return Err(Refusal::Usage);
    }
    if (usize::from(c.input_len), usize::from(c.output_len)) != (REPORT_LEN, REPORT_LEN) {
        return Err(Refusal::Size);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_configuration_collection_passes() {
        let good = Collection {
            vid: VID,
            pid: 0xC367,
            usage_page: USAGE_PAGE,
            usage: USAGE,
            input_len: 64,
            output_len: 64,
            ..Collection::default()
        };
        assert_eq!(check(&good), Ok(()));
        let cases = [
            // The bootloader of the same chip.
            (
                Collection {
                    pid: 0x2F00,
                    ..good.clone()
                },
                Refusal::Device,
            ),
            (
                Collection {
                    vid: 0x31E3,
                    ..good.clone()
                },
                Refusal::Device,
            ),
            // The keyboard itself.
            (
                Collection {
                    usage_page: 1,
                    usage: 6,
                    ..good.clone()
                },
                Refusal::Usage,
            ),
            (
                Collection {
                    usage: 0x92,
                    ..good.clone()
                },
                Refusal::Usage,
            ),
            (
                Collection {
                    output_len: 65,
                    ..good.clone()
                },
                Refusal::Size,
            ),
            (
                Collection {
                    input_len: 33,
                    ..good.clone()
                },
                Refusal::Size,
            ),
        ];
        for (collection, refusal) in cases {
            assert_eq!(check(&collection), Err(refusal), "{collection:?}");
        }
    }
}
