//! A stand-in P6, and the rules every brand without a vendor library keeps.

use led_core::testing::{StandIn, hid_rules};

use super::*;

/// The keyboard: its firmware, the effect it has saved and the colours in its memory.
#[derive(Clone, Debug, PartialEq)]
struct Board {
    firmware: u8,
    effect: u8,
    rows: [[u8; 9]; 2],
}

/// Takes one report as the board does, and gives its answer to a question.
fn take(board: &mut Board, report: &[u8]) -> Option<Vec<u8>> {
    match report[1] {
        packet::INFO => return Some(vec![0, packet::INFO, MODEL, board.firmware]),
        packet::READ_EFFECT => return Some(vec![0, packet::READ_EFFECT, board.effect]),
        // Setting an effect empties the memory of the colours.
        packet::SET_EFFECT => {
            board.effect = report[2];
            board.rows = Default::default();
        }
        packet::ROW => board.rows[usize::from(report[2])].copy_from_slice(&report[3..12]),
        _ => {}
    }
    None
}

#[test]
fn keeps_the_rules() {
    let known = Board {
        firmware: FIRMWARE,
        effect: 5,
        rows: Default::default(),
    };
    let stand = StandIn {
        usb: P6,
        unknown: Board {
            firmware: FIRMWARE + 1,
            ..known.clone()
        },
        other: Board {
            effect: 7,
            ..known.clone()
        },
        known,
        take,
        sets_mode: |report| report[1] == packet::SET_EFFECT,
    };
    hid_rules(|| Acme, &stand);
}

#[test]
fn a_colour_goes_to_the_cell_of_its_key() {
    let mut frame = [Rgb::BLACK; 6];
    frame[4] = Rgb::new(1, 2, 3);
    let [_, second] = packet::rows(&Layout::generic_grid(2, 3), &frame);
    assert_eq!(second, [0, packet::ROW, 1, 0, 0, 0, 1, 2, 3, 0, 0, 0]);
}
