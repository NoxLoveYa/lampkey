//! Which HID collection may be sent the live light.

use std::collections::BTreeMap;

use crate::report::{REPORT_ID, REPORT_LEN};

pub const VID: u16 = 0x258A;
pub const PID: u16 = 0x0049;
const USAGE_PAGE: u16 = 0xFF00;
const USAGE: u16 = 1;

/// One HID collection as Windows describes it.
#[derive(Debug, Clone, Default)]
pub struct Collection {
    pub vid: u16,
    pub pid: u16,
    pub version: u16,
    /// Read for [`VID`]:[`PID`] only.
    pub product: String,
    pub usage_page: u16,
    pub usage: u16,
    /// Length of the collection's longest feature report, id included.
    pub feature_len: u16,
    /// Payload bits of each feature report, by report id.
    pub features: BTreeMap<u8, u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    OtherDevice,
    OtherUsage,
    NoLiveReport,
    OtherSize,
    /// A longer feature report sits in the same collection: Windows then wants a buffer of that length, which is
    /// not the report this crate sends.
    SharedCollection,
}

pub fn check(c: &Collection) -> Result<(), Refusal> {
    if (c.vid, c.pid) != (VID, PID) {
        return Err(Refusal::OtherDevice);
    }
    if (c.usage_page, c.usage) != (USAGE_PAGE, USAGE) {
        return Err(Refusal::OtherUsage);
    }
    match c.features.get(&REPORT_ID) {
        None => Err(Refusal::NoLiveReport),
        Some(&bits) if bits as usize != (REPORT_LEN - 1) * 8 => Err(Refusal::OtherSize),
        Some(_) if usize::from(c.feature_len) != REPORT_LEN => Err(Refusal::SharedCollection),
        Some(_) => Ok(()),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum NoPick {
    Absent,
    Differs,
    Several,
}

/// The index of the one collection that passes [`check`].
pub fn pick<'a>(collections: impl IntoIterator<Item = &'a Collection>) -> Result<usize, NoPick> {
    let mut found = Err(NoPick::Absent);
    for (index, c) in collections.into_iter().enumerate() {
        match check(c) {
            Ok(()) if found.is_ok() => return Err(NoPick::Several),
            Ok(()) => found = Ok(index),
            Err(Refusal::OtherDevice) => {}
            Err(_) if found == Err(NoPick::Absent) => found = Err(NoPick::Differs),
            Err(_) => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection(features: &[(u8, u32)], feature_len: u16) -> Collection {
        Collection {
            vid: VID,
            pid: PID,
            usage_page: USAGE_PAGE,
            usage: USAGE,
            feature_len,
            features: features.iter().map(|&(id, b)| (id, b * 8)).collect(),
            ..Collection::default()
        }
    }

    #[test]
    fn accepts_the_known_sizes() {
        assert_eq!(check(&collection(&[(8, 381)], 382)), Ok(()));
        assert_eq!(check(&collection(&[(5, 5), (8, 381)], 382)), Ok(()));
    }

    #[test]
    fn refuses_anything_else() {
        let good = collection(&[(8, 381)], 382);
        let cases = [
            (collection(&[(5, 5)], 6), Refusal::NoLiveReport),
            (collection(&[(8, 380)], 381), Refusal::OtherSize),
            (collection(&[(8, 382)], 383), Refusal::OtherSize),
            (
                collection(&[(6, 1031), (8, 381)], 1032),
                Refusal::SharedCollection,
            ),
            (
                Collection {
                    usage_page: 0xFF01,
                    ..good.clone()
                },
                Refusal::OtherUsage,
            ),
            (
                Collection {
                    usage: 2,
                    ..good.clone()
                },
                Refusal::OtherUsage,
            ),
            (
                Collection {
                    pid: 0x004A,
                    ..good.clone()
                },
                Refusal::OtherDevice,
            ),
        ];
        for (c, refusal) in cases {
            assert_eq!(check(&c), Err(refusal), "{c:?}");
        }
    }

    #[test]
    fn picks_exactly_one() {
        let good = collection(&[(8, 381)], 382);
        let other = collection(&[(5, 5)], 6);
        let foreign = Collection::default();
        assert_eq!(pick([&foreign, &other, &good]), Ok(2));
        assert_eq!(pick([&good, &other]), Ok(0));
        assert_eq!(pick([&foreign]), Err(NoPick::Absent));
        assert_eq!(pick([&foreign, &other]), Err(NoPick::Differs));
        assert_eq!(pick([&good, &good]), Err(NoPick::Several));
    }
}
