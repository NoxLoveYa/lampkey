//! Feature report 8, the live light: it takes effect at once and stays until the next one.

use led_core::Rgb;

/// Lights one report can set. Which key each one belongs to depends on the model.
pub const SLOTS: usize = 126;
pub const REPORT_ID: u8 = 0x08;
/// The whole report: the id, three header bytes, then red, green and blue of every slot.
pub const REPORT_LEN: usize = HEADER.len() + SLOTS * 3;
const HEADER: [u8; 4] = [REPORT_ID, 0x0A, 0x7A, 0x01];

pub fn live(colours: &[Rgb; SLOTS]) -> [u8; REPORT_LEN] {
    let mut report = [0; REPORT_LEN];
    report[..HEADER.len()].copy_from_slice(&HEADER);
    let (slots, _) = report[HEADER.len()..].as_chunks_mut::<3>();
    for (bytes, colour) in slots.iter_mut().zip(colours) {
        *bytes = [colour.r, colour.g, colour.b];
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_length_and_slot_offsets() {
        let mut colours = [Rgb::BLACK; SLOTS];
        colours[0] = Rgb::new(1, 2, 3);
        colours[1] = Rgb::new(4, 5, 6);
        colours[SLOTS - 1] = Rgb::new(7, 8, 9);
        let report = live(&colours);
        assert_eq!(report.len(), 382);
        assert_eq!(report[..4], [0x08, 0x0A, 0x7A, 0x01]);
        assert_eq!(report[4..10], [1, 2, 3, 4, 5, 6]);
        assert_eq!(report[379..], [7, 8, 9]);
        assert!(report[10..379].iter().all(|&b| b == 0));
    }
}
