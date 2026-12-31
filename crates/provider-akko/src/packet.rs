//! Every report this crate can send, and how the answers read: here what every Akko board takes, in the modules below
//! what one model takes besides. A [`Report`] is made by the constructors in these files and in no other way, so a
//! command without one is not sent. None writes a per-key picture or animation (`0x0C`, `0x12`), which the keyboard
//! saves in its flash memory.
//!
//! Command `0x07` is saved too. All it can carry is a [`Lighting`]: a constant of a model, or one that the keyboard
//! itself reported.

use std::fmt;

#[cfg(any(test, feature = "untested-boards"))]
pub mod he5075;

/// Report id 0 and 64 bytes, in both directions.
pub const REPORT_LEN: usize = 65;

pub const IDENTIFY: u8 = 0x8F;
pub const READ_LIGHTING: u8 = 0x87;
pub const SET_LIGHTING: u8 = 0x07;

/// The documented ranges of a lighting.
const MOST_MODE: u8 = 25;
const MOST_SPEED: u8 = 4;
const MOST_BRIGHTNESS: u8 = 4;

/// The keyboard's lighting setting: mode, speed, brightness, options, red, green, blue.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lighting([u8; 7]);

impl Lighting {
    /// From the answer to [`Report::read_lighting`], the report id first. `None` for anything else, and for values that
    /// are not documented: those are not sent back.
    pub fn parse(answer: &[u8]) -> Option<Self> {
        let fields: [u8; 7] = answer.get(2..9)?.try_into().ok()?;
        let [mode, speed, brightness, ..] = fields;
        let documented = answer[1] == READ_LIGHTING
            && mode <= MOST_MODE
            && speed <= MOST_SPEED
            && brightness <= MOST_BRIGHTNESS;
        documented.then_some(Self(fields))
    }

    pub fn mode(self) -> u8 {
        self.0[0]
    }
}

/// For the log, which is where a tester reads what was found on the board.
impl fmt::Display for Lighting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [mode, speed, brightness, options, r, g, b] = self.0;
        write!(
            f,
            "mode {mode}, speed {speed}, brightness {brightness}, options {options:#04x}, colour #{r:02x}{g:02x}{b:02x}"
        )
    }
}

/// A feature report, ready to be written.
pub struct Report([u8; REPORT_LEN]);

impl Report {
    /// The checksum follows the `covered` bytes of the command, which it covers.
    fn new(payload: &[u8], covered: usize) -> Self {
        let mut bytes = [0; REPORT_LEN];
        bytes[1..=payload.len()].copy_from_slice(payload);
        let sum = bytes[1..=covered]
            .iter()
            .fold(0u8, |sum, &b| sum.wrapping_add(b));
        bytes[1 + covered] = !sum;
        Self(bytes)
    }

    /// The report id first.
    pub fn bytes(&self) -> &[u8; REPORT_LEN] {
        &self.0
    }

    /// Asks for the device id and the firmware version.
    pub fn identify() -> Self {
        Self::new(&[IDENTIFY], 7)
    }

    pub fn read_lighting() -> Self {
        Self::new(&[READ_LIGHTING], 7)
    }

    pub fn set_lighting(lighting: &Lighting) -> Self {
        let mut payload = [SET_LIGHTING; 8];
        payload[1..].copy_from_slice(&lighting.0);
        Self::new(&payload, 8)
    }
}

/// The device id and firmware version in a whole answer to [`Report::identify`].
pub fn identity(answer: &[u8]) -> (u32, u16) {
    (
        u32::from_le_bytes([answer[2], answer[3], answer[4], answer[5]]),
        u16::from_le_bytes([answer[8], answer[9]]),
    )
}

#[cfg(test)]
mod tests {
    use led_core::Rgb;

    use super::*;

    /// Everything that can be sent: its command, its checksum and nothing after it.
    #[test]
    fn every_report_is_a_documented_one() {
        let reports = [
            (IDENTIFY, 7, Report::identify()),
            (READ_LIGHTING, 7, Report::read_lighting()),
            (SET_LIGHTING, 8, Report::set_lighting(&he5075::LIVE)),
            (SET_LIGHTING, 8, Report::set_lighting(&he5075::DEFAULT)),
            (he5075::COLOUR, 7, Report::colour(Rgb::new(9, 8, 7))),
        ];
        for (command, covered, report) in &reports {
            let bytes = report.bytes();
            assert_eq!((bytes[0], bytes[1]), (0, *command));
            let sum = bytes[1..=covered + 1]
                .iter()
                .fold(0u8, |sum, &b| sum.wrapping_add(b));
            assert_eq!(sum, 0xFF, "{:?}", &bytes[..10]);
            assert!(bytes[covered + 2..].iter().all(|&b| b == 0));
        }
        // The documented bytes of the question for the device id.
        assert_eq!(
            Report::identify().bytes()[..9],
            [0, 0x8F, 0, 0, 0, 0, 0, 0, 0x70]
        );
    }

    #[test]
    fn a_lighting_out_of_the_documented_ranges_is_not_read() {
        assert!(Lighting::parse(&[0, READ_LIGHTING, 25, 4, 4, 0, 0, 0, 0]).is_some());
        for bad in [[26, 0, 4], [1, 5, 4], [1, 0, 5]] {
            let answer = [0, READ_LIGHTING, bad[0], bad[1], bad[2], 0, 0, 0, 0];
            assert_eq!(Lighting::parse(&answer), None, "{bad:?}");
        }
        assert_eq!(Lighting::parse(&[0, IDENTIFY, 1, 0, 0, 0, 0, 0, 0]), None);
    }
}
