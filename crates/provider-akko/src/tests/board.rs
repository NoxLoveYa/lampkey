//! A stand-in 5075 V3 HE: what the protocol notes describe, at the level of HID reports. It shows that the crate agrees
//! with that reading of them, not that the reading is right.

use std::io;

use led_core::{HidLink, HidPort};

use crate::packet::{self, REPORT_LEN, he5075};

/// The lighting it has of its own: mode, speed, brightness, options, colour.
pub const OWN: [u8; 7] = [4, 2, 3, 7, 255, 0, 128];

#[derive(Clone, Debug, PartialEq)]
pub struct Keyboard {
    pub device_id: u32,
    /// Saved in flash.
    pub lighting: [u8; 7],
    /// The streamed colour, in memory.
    pub streamed: [u8; 3],
}

impl Keyboard {
    pub fn with(lighting: [u8; 7]) -> Self {
        Self {
            device_id: 3357,
            lighting,
            streamed: [0; 3],
        }
    }
}

/// Takes one report as the board does, and gives its answer to a question.
pub fn take(board: &mut Keyboard, report: &[u8]) -> Option<Vec<u8>> {
    // A wrong checksum is dropped.
    let covered = if report[1] == packet::SET_LIGHTING {
        8
    } else {
        7
    };
    let sum = report[1..=covered + 1]
        .iter()
        .fold(0u8, |sum, &b| sum.wrapping_add(b));
    if sum != 0xFF {
        return None;
    }
    let mut answer = vec![0, report[1]];
    match report[1] {
        packet::IDENTIFY => {
            answer.extend(board.device_id.to_le_bytes());
            answer.extend([0, 0]);
            answer.extend(0x0107u16.to_le_bytes());
        }
        packet::READ_LIGHTING => answer.extend(board.lighting),
        // Setting a lighting ends what was streamed.
        packet::SET_LIGHTING => {
            board.lighting.copy_from_slice(&report[2..9]);
            board.streamed = [0; 3];
            return None;
        }
        he5075::COLOUR => {
            board.streamed.copy_from_slice(&report[2..5]);
            return None;
        }
        _ => return None,
    }
    Some(answer)
}

fn whole(mut report: Vec<u8>) -> Vec<u8> {
    report.resize(REPORT_LEN, 0);
    report
}

/// The whole answer that says this lighting.
pub fn answer_of(lighting: [u8; 7]) -> Vec<u8> {
    whole([&[0, packet::READ_LIGHTING][..], &lighting].concat())
}

/// The board behind a feature report that is late: the first look after a question shows what was there before.
pub struct Slow {
    pub board: Keyboard,
    /// What the feature report holds.
    pub held: Vec<u8>,
    /// Until it has answered, the report holds the question.
    pub shows_question: bool,
    coming: Option<Vec<u8>>,
}

impl Slow {
    pub fn new(board: Keyboard) -> Self {
        Self {
            board,
            held: whole(Vec::new()),
            shows_question: false,
            coming: None,
        }
    }

    fn write(&mut self, report: &[u8]) {
        if let Some(answer) = self.coming.take() {
            self.held = answer;
        }
        let report = whole(report.to_vec());
        if let Some(answer) = take(&mut self.board, &report) {
            if self.shows_question {
                self.held = report;
            }
            self.coming = Some(whole(answer));
        }
    }
}

impl HidPort for Slow {
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>> {
        self.write(question);
        for _ in 0..3 {
            let report = self.held.clone();
            if let Some(answer) = self.coming.take() {
                self.held = answer;
            }
            if is_answer(&report) {
                return Ok(report);
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

impl HidLink for Slow {
    fn send(&mut self, report: &[u8]) -> io::Result<()> {
        self.write(report);
        Ok(())
    }
}
