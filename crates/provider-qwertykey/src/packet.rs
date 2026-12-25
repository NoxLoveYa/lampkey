//! Every report this crate can send, and how the replies read. A [`Report`] can only be made by the constructors
//! here, and only a `Report` can be written to a keyboard: a command that is not in this file cannot be sent. In
//! particular nothing here writes colour set 0 or 1, which the keyboard saves in its flash memory.

use led_core::Rgb;

use crate::slots::SLOTS;

/// Report id of both directions.
pub const REPORT_ID: u8 = 1;
/// A report with its id.
pub const REPORT_LEN: usize = 64;

pub const CMD_LIGHTING: u8 = 7;
pub const CMD_COLOURS: u8 = 9;
pub const CMD_INFO: u8 = 13;

/// The one colour set that lives in the keyboard's RAM only. Sets 0 and 1 are saved in flash.
const LIVE_SET: u8 = 2;
const CURRENT_SET: u8 = 32;

/// Slots in one page of colours.
pub const PAGE_SLOTS: usize = 18;
/// Pages that cover all slots. A write to the last one makes the keyboard repaint.
pub const PAGES: usize = SLOTS.div_ceil(PAGE_SLOTS);

/// The lighting mode that shows a colour set.
pub const CUSTOM_MODE: u8 = 10;
/// The brightest of the five levels.
pub const FULL_BRIGHTNESS: u8 = 4;

/// One of the two colour sets saved in the keyboard. There is no way to name one in a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedSet {
    Zero,
    One,
}

impl SavedSet {
    /// The number that asks for this set, and that its replies carry.
    pub fn read_code(self) -> u8 {
        match self {
            SavedSet::Zero => 128,
            SavedSet::One => 129,
        }
    }
}

/// The keyboard's own lighting setting, as its command 7 reads and writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lighting {
    pub mode: u8,
    pub brightness: u8,
    pub speed: u8,
    pub foreground: [u8; 3],
    pub background: [u8; 3],
    pub direction: u8,
    pub full_colour: u8,
    /// Not zero: the lights are off.
    pub off: u8,
}

impl Lighting {
    /// From the reply to [`Report::read_lighting`] (without the report id); `None` for anything else.
    pub fn parse(data: &[u8]) -> Option<Lighting> {
        let d = data.get(..17)?;
        (d[0] == CMD_LIGHTING && d[4] == 12).then(|| Lighting {
            mode: d[5],
            brightness: d[6],
            speed: d[7],
            foreground: [d[8], d[9], d[10]],
            background: [d[11], d[12], d[13]],
            direction: d[14],
            full_colour: d[15],
            off: d[16],
        })
    }
}

/// An output report, ready to be written.
pub struct Report([u8; REPORT_LEN]);

impl Report {
    fn new(payload: &[u8]) -> Report {
        let mut bytes = [0; REPORT_LEN];
        bytes[0] = REPORT_ID;
        bytes[1..=payload.len()].copy_from_slice(payload);
        Report(bytes)
    }

    pub fn bytes(&self) -> &[u8; REPORT_LEN] {
        &self.0
    }

    /// Asks for the model and firmware text.
    pub fn info() -> Report {
        Report::new(&[CMD_INFO])
    }

    /// Asks for the lighting setting.
    pub fn read_lighting() -> Report {
        Report::new(&[CMD_LIGHTING, 1])
    }

    /// Asks which colour set the custom mode shows.
    pub fn read_current_set() -> Report {
        Report::new(&[CMD_COLOURS, CURRENT_SET])
    }

    /// Asks for one of the saved colour sets.
    pub fn read_set(set: SavedSet) -> Report {
        Report::new(&[CMD_COLOURS, set.read_code()])
    }

    /// One page of the live colours, never of a saved set. `page` is below [`PAGES`].
    pub fn page(page: usize, colours: &[Rgb; SLOTS]) -> Report {
        assert!(page < PAGES, "page {page} of {PAGES}");
        let slots = &colours[page * PAGE_SLOTS..SLOTS.min((page + 1) * PAGE_SLOTS)];
        let mut payload = [0; REPORT_LEN - 1];
        payload[..5].copy_from_slice(&[
            CMD_COLOURS,
            LIVE_SET,
            0,
            page as u8,
            (slots.len() * 3) as u8,
        ]);
        for (to, colour) in payload[5..].as_chunks_mut::<3>().0.iter_mut().zip(slots) {
            *to = [colour.r, colour.g, colour.b];
        }
        Report::new(&payload)
    }

    /// Whether `data` (a reply without its report id) answers a page write.
    pub fn is_page_reply(data: &[u8]) -> bool {
        data.starts_with(&[CMD_COLOURS, LIVE_SET])
    }

    /// Sets the lighting. The keyboard saves it in flash, so this is never sent per frame.
    pub fn set_lighting(to: &Lighting) -> Report {
        let [fr, fg, fb] = to.foreground;
        let [br, bg, bb] = to.background;
        // The last byte is the vendor's sleep timer, which this firmware does not read.
        Report::new(&[
            CMD_LIGHTING,
            0,
            0,
            0,
            14,
            to.mode,
            to.brightness,
            to.speed,
            fr,
            fg,
            fb,
            br,
            bg,
            bb,
            to.direction,
            to.full_colour,
            to.off,
            0,
        ])
    }
}

/// The text of a reply to [`Report::info`] (without the report id); `None` for its other reply (the build date).
pub fn info_text(data: &[u8]) -> Option<String> {
    if data.first() != Some(&CMD_INFO) || data.get(3) != Some(&0) {
        return None;
    }
    let len = usize::from(*data.get(4)?);
    let text = data.get(5..)?;
    let text: String = text[..len.min(text.len())]
        .iter()
        .take_while(|&&b| b != 0)
        .filter(|b| b.is_ascii_graphic() || **b == b' ')
        .map(|&b| char::from(b))
        .collect();
    (!text.is_empty()).then_some(text)
}

/// The fields of the info text: `W669,01,KB,ML,CK61USQMHMHEARGB,V3.22.04`.
pub fn model_of(text: &str) -> Option<&str> {
    text.split(',').nth(4)
}

pub fn firmware_of(text: &str) -> Option<String> {
    let version = text.split(',').nth(5)?.trim_start_matches('V');
    (!version.is_empty()).then(|| version.replace('_', "."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lighting() -> Lighting {
        Lighting {
            mode: 5,
            brightness: 3,
            speed: 2,
            foreground: [1, 2, 3],
            background: [4, 5, 6],
            direction: 7,
            full_colour: 1,
            off: 0,
        }
    }

    #[test]
    fn a_page_write_carries_the_live_set_and_its_colours() {
        let mut colours = [Rgb::BLACK; SLOTS];
        colours[18] = Rgb::new(10, 20, 30);
        colours[SLOTS - 1] = Rgb::new(40, 50, 60);
        let second = Report::page(1, &colours);
        assert_eq!(&second.bytes()[..9], &[1, 9, 2, 0, 1, 54, 10, 20, 30]);
        let last = Report::page(PAGES - 1, &colours);
        // The last page holds the six slots that are left.
        assert_eq!((PAGES, &last.bytes()[..6]), (8, &[1, 9, 2, 0, 7, 18][..]));
        assert_eq!(&last.bytes()[21..24], &[40, 50, 60]);
        assert!(last.bytes()[24..].iter().all(|&b| b == 0));
    }

    /// Everything that can be sent, byte for byte at the two places that decide what a command 9 does.
    #[test]
    fn no_report_writes_a_saved_colour_set() {
        let colours = [Rgb::WHITE; SLOTS];
        let mut reports = vec![
            Report::info(),
            Report::read_lighting(),
            Report::read_current_set(),
            Report::read_set(SavedSet::Zero),
            Report::read_set(SavedSet::One),
            Report::set_lighting(&lighting()),
        ];
        reports.extend((0..PAGES).map(|p| Report::page(p, &colours)));
        for report in &reports {
            let b = report.bytes();
            assert!([CMD_INFO, CMD_LIGHTING, CMD_COLOURS].contains(&b[1]));
            if b[1] == CMD_COLOURS {
                // With data (a length) it is a write, and only of the live set; without, a read.
                match b[5] {
                    0 => assert!([CURRENT_SET, 128, 129].contains(&b[2]) && b[3..] == [0; 61]),
                    _ => assert_eq!(b[2], LIVE_SET),
                }
            }
        }
    }

    #[test]
    fn the_lighting_reply_is_what_the_write_sends_back() {
        let l = lighting();
        let mut reply = [0u8; 63];
        reply[..17].copy_from_slice(&[7, 1, 0, 0, 12, 5, 3, 2, 1, 2, 3, 4, 5, 6, 7, 1, 0]);
        assert_eq!(Lighting::parse(&reply), Some(l));
        assert_eq!(
            &Report::set_lighting(&l).bytes()[..19],
            &[1, 7, 0, 0, 0, 14, 5, 3, 2, 1, 2, 3, 4, 5, 6, 7, 1, 0, 0]
        );
        assert_eq!(Lighting::parse(&reply[..16]), None);
    }

    #[test]
    fn the_info_text_gives_model_and_firmware() {
        let text = "W669,01,KB,ML,CK61USQMHMHEARGB,V3_22_04";
        let mut reply = [0u8; 63];
        reply[0] = 13;
        reply[4] = 50;
        reply[5..5 + text.len()].copy_from_slice(text.as_bytes());
        assert_eq!(info_text(&reply).as_deref(), Some(text));
        assert_eq!(model_of(text), Some("CK61USQMHMHEARGB"));
        assert_eq!(firmware_of(text).as_deref(), Some("3.22.04"));
        reply[3] = 1;
        assert_eq!(info_text(&reply), None, "the build date is not the model");
    }
}
