//! Asking an Akko board and setting its lighting, the same on every model.
//!
//! An answer is read from the feature report that the board holds, and until the board has made the new one, that report
//! can still hold an earlier answer, or the question itself. The shared `ask` reads again while it is not given what it
//! takes. What it cannot tell apart is seen to here: an answer has the question's command and is not the question, and
//! the device id is asked before the lighting is read, so that no lighting read earlier is in the report any more. What
//! is read there is what the board gets back.

use std::{io, thread, time::Duration};

use led_core::{HidLink, HidPort};

use crate::packet::{self, Lighting, REPORT_LEN, Report};

/// Reports are kept this far apart: some Akko boards are known to need it.
pub const GAP: Duration = Duration::from_millis(12);
/// After a lighting was set: the board saves it, how long that takes is not documented, and what comes meanwhile may be
/// lost.
const SAVE: Duration = Duration::from_millis(100);

fn ask(port: &mut dyn HidPort, question: &Report) -> io::Result<Vec<u8>> {
    let question = question.bytes();
    port.ask(question, &|answer| {
        answer.len() == REPORT_LEN && answer[1] == question[1] && answer[1..] != question[1..]
    })
}

/// The device id and the firmware version.
pub fn identify(port: &mut dyn HidPort) -> io::Result<(u32, u16)> {
    ask(port, &Report::identify()).map(|answer| packet::identity(&answer))
}

/// The answer that says how the board is lit now ([`Lighting::parse`]).
pub fn lighting(port: &mut dyn HidPort) -> io::Result<Vec<u8>> {
    identify(port)?;
    ask(port, &Report::read_lighting())
}

/// Sets a lighting, which the board saves: never with a frame.
pub fn set_lighting(link: &mut dyn HidLink, lighting: &Lighting) -> io::Result<()> {
    link.send(Report::set_lighting(lighting).bytes())?;
    thread::sleep(SAVE);
    Ok(())
}
