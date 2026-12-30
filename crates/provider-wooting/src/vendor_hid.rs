//! Where a Wooting takes questions, and the only boards that are ever sent one.
//!
//! The ids are those of the boards while they run their application: each model of `models::all()` with the ids of its
//! three gamepad modes (`pid | 0..=2`, the SDK's `V2_ALT_PID_*`), and the old One and Two. Sources: `PID_ALT_CHECK` in
//! the Wooting RGB SDK v1.8.0 (<https://github.com/WootingKb/wooting-rgb-sdk/blob/v1.8.0/src/wooting-usb.c>), and the
//! udev rules of Wooting's help page (<https://help.wooting.io/article/147>) and of
//! <https://github.com/ublue-os/packages/blob/1ecb9d8d2b3c83846ceaf09b8e28c49ce74834cf/packages/ublue-os-udev-rules/src/udev-rules.d/70-wooting.rules>.
//! The latter also name the ids of boards whose firmware is being updated (`121f`, `122f`, `123f`, `130f`, `131f`,
//! `03eb:2402`, `03eb:2403`): none of those is here.
//!
//! The shape is that of the `FF55` collection: usage 1, a feature report of 7 bytes on report 1, input reports of up to
//! 2046. From the report descriptor of a Two HE (ARM) (<https://github.com/hrvach/deskhop/issues/335>), and the same
//! for a 60HE+ (<https://github.com/eng1n88r/wooting/blob/main/docs/protocol.md>).

use led_core::{AppId, VendorHid};

pub const HID: VendorHid = VendorHid {
    usage_page: 0xFF55,
    usage: 1,
    input_report: 2047,
    feature_report: 8,
    boards: BOARDS,
};

/// A board with this product id on Wooting's own vendor id, of the model with the other one.
const fn board(pid: u16, model: u16) -> AppId {
    AppId {
        usb: (0x31E3, pid),
        model: (0x31E3, model),
    }
}

/// The old One and Two, on Atmel's vendor id.
const fn legacy(pid: u16, model: u16) -> AppId {
    AppId {
        usb: (0x03EB, pid),
        model: (0x31E3, model),
    }
}

#[rustfmt::skip]
const BOARDS: &[AppId] = &[
    // One, Two
    legacy(0xFF01, 0x1100),
    board(0x1100, 0x1100), board(0x1101, 0x1100), board(0x1102, 0x1100),
    legacy(0xFF02, 0x1200),
    board(0x1200, 0x1200), board(0x1201, 0x1200), board(0x1202, 0x1200),
    // Two Lekker Edition, Two HE, Two HE (ARM)
    board(0x1210, 0x1210), board(0x1211, 0x1210), board(0x1212, 0x1210),
    board(0x1220, 0x1220), board(0x1221, 0x1220), board(0x1222, 0x1220),
    board(0x1230, 0x1230), board(0x1231, 0x1230), board(0x1232, 0x1230),
    // 60HE, 60HE (ARM), 60HE+, 60HE V2
    board(0x1300, 0x1300), board(0x1301, 0x1300), board(0x1302, 0x1300),
    board(0x1310, 0x1310), board(0x1311, 0x1310), board(0x1312, 0x1310),
    board(0x1320, 0x1320), board(0x1321, 0x1320), board(0x1322, 0x1320),
    board(0x1340, 0x1340), board(0x1341, 0x1340), board(0x1342, 0x1340),
    // 80HE
    board(0x1400, 0x1400), board(0x1401, 0x1400), board(0x1402, 0x1400),
    // UwU, UwU RGB
    board(0x1500, 0x1500), board(0x1501, 0x1500), board(0x1502, 0x1500),
    board(0x1510, 0x1510), board(0x1511, 0x1510), board(0x1512, 0x1510),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models;

    #[test]
    fn the_list_has_the_three_modes_of_every_model_and_no_update_mode() {
        let mut expected = vec![(0x03EB, 0xFF01), (0x03EB, 0xFF02)];
        for model in models::all() {
            for pid in [model.pid, model.pid | 1, model.pid | 2] {
                expected.push((0x31E3, pid));
            }
        }
        let mut listed: Vec<_> = BOARDS.iter().map(|b| b.usb).collect();
        listed.sort_unstable();
        expected.sort_unstable();
        assert_eq!(listed, expected);
        for board in BOARDS {
            let model = models::by_pid(board.usb.1).map(|m| (0x31E3, m.pid));
            assert_eq!(Some(board.model), model, "{:04x?}", board.usb);
        }
    }
}
