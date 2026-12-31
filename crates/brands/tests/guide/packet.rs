//! All that this crate can send: two questions, the effect and the colours. Report id 0 in front.

use led_core::{Layout, Rgb};

pub const INFO: u8 = 1;
pub const READ_EFFECT: u8 = 2;
/// Saved by the board.
pub const SET_EFFECT: u8 = 3;
/// The colours of one row, kept in the board's memory only.
pub const ROW: u8 = 4;
/// The effect that shows the rows.
pub const LIVE: u8 = 0x10;

/// The light matrix of the P6.
pub const ROWS: u8 = 2;
pub const COLUMNS: u8 = 3;

/// A row: the report id, the command, the row and three bytes a light.
type Row = [u8; 3 + 3 * COLUMNS as usize];

pub fn info() -> [u8; 2] {
    [0, INFO]
}

pub fn read_effect() -> [u8; 2] {
    [0, READ_EFFECT]
}

pub fn set_effect(effect: u8) -> [u8; 3] {
    [0, SET_EFFECT, effect]
}

/// One report for each row. A cell without a key stays dark.
pub fn rows(layout: &Layout, frame: &[Rgb]) -> [Row; ROWS as usize] {
    let mut rows = [Row::default(); ROWS as usize];
    for (number, row) in (0..).zip(&mut rows) {
        row[1] = ROW;
        row[2] = number;
    }
    for (key, color) in layout.keys.iter().zip(frame) {
        let (row, column) = key.matrix;
        let at = 3 + 3 * usize::from(column);
        rows[usize::from(row)][at..at + 3].copy_from_slice(&[color.r, color.g, color.b]);
    }
    rows
}
