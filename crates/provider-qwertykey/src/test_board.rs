//! What the daemon's keyboard test asks about this protocol.

use std::time::Duration;

use led_core::{
    DeviceId, ProviderError,
    test_board::{BoardReading, TestBoard},
};

use crate::{
    board::{Board, Way},
    gate::{self, Collection},
    packet::{self, Lighting, SavedSet},
    provider::QwertyKeyProvider,
    trace::Trace,
};

const WAYS: [(Way, &str); 2] = [
    (Way::Pages, "colour pages (command 9, set 2) only"),
    (
        Way::SwitchFirst,
        "command 7 to mode 10 first, then colour pages",
    ),
];

fn reading(board: &mut Board, trace: &mut Trace) -> std::io::Result<BoardReading> {
    let mut reading = BoardReading::default();
    board.identify(trace)?;
    reading.model_text = board.text.clone();
    reading.known_model = board.known();
    reading.firmware = board.text.as_deref().and_then(packet::firmware_of);
    if reading.model_text.is_none() {
        reading
            .notes
            .push("no reply to the model question (command 13)".into());
        return Ok(reading);
    }
    let lighting = board.lighting(trace)?;
    if lighting.is_none() {
        reading
            .notes
            .push("no reply to reading the lighting (command 7)".into());
    }
    reading.lighting = lighting.map(describe_lighting);
    // Command 9 is only known on this model; another one gets no more questions.
    if !reading.known_model {
        return Ok(reading);
    }
    match board.current_set(trace)? {
        Some(set) => {
            let line = reading.lighting.take().unwrap_or_default();
            reading.lighting = Some(format!("{line}; custom colour set {set} selected"));
        }
        None => reading
            .notes
            .push("no reply to reading the selected colour set (command 9)".into()),
    }
    for (number, set) in [SavedSet::Zero, SavedSet::One].into_iter().enumerate() {
        let colours = board.saved_set(trace, set)?;
        if colours.is_none() {
            reading
                .notes
                .push(format!("saved colour set {number} could not be read whole"));
        }
        reading.stored.push(colours);
    }
    Ok(reading)
}

fn describe_lighting(l: Lighting) -> String {
    let [fr, fg, fb] = l.foreground;
    let [br, bg, bb] = l.background;
    format!(
        "mode {}, brightness {} of 4, speed {}, colour #{fr:02x}{fg:02x}{fb:02x}, background #{br:02x}{bg:02x}{bb:02x}, \
         direction {}, full colour {}, lights {}",
        l.mode,
        l.brightness,
        l.speed,
        l.direction,
        l.full_colour,
        if l.off == 0 { "on" } else { "off" },
    )
}

fn collection_line(c: &Collection) -> String {
    let used = if gate::check(c).is_ok() {
        "  <- used for the lights"
    } else {
        ""
    };
    format!(
        "  usage page {:04x}, usage {:04x}, report bytes in/out/feature {}/{}/{}{used}",
        c.usage_page, c.usage, c.input_len, c.output_len, c.feature_len
    )
}

impl TestBoard for QwertyKeyProvider {
    fn describe(&mut self, dev: &DeviceId) -> Result<Vec<String>, ProviderError> {
        let index = self.index_of(dev)?;
        let pid = self.boards[index].board.pid;
        let collections: Vec<Collection> = self
            .bus
            .list()?
            .into_iter()
            .map(|f| f.collection)
            .filter(|c| c.vid == gate::VID && c.pid == pid)
            .collect();
        let Some(first) = collections.first() else {
            return Err(ProviderError::Disconnected);
        };
        let mut lines = vec![format!(
            "USB {:04x}:{:04x}, bcdDevice {:04x}, product \"{}\"",
            first.vid,
            first.pid,
            first.version,
            first
                .product
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect::<String>()
        )];
        lines.push("HID collections with these ids:".into());
        lines.extend(collections.iter().map(collection_line));
        Ok(lines)
    }

    fn read(&mut self, dev: &DeviceId) -> Result<BoardReading, ProviderError> {
        let index = self.index_of(dev)?;
        match reading(&mut self.boards[index].board, &mut self.trace) {
            Ok(reading) => Ok(reading),
            Err(e) => {
                log::warn!("reading the keyboard failed: {e}");
                Err(self.lose(index))
            }
        }
    }

    fn ways(&self) -> &'static [&'static str] {
        const NAMES: [&str; 2] = [WAYS[0].1, WAYS[1].1];
        &NAMES
    }

    fn set_way(&mut self, dev: &DeviceId, way: u8) -> Result<(), ProviderError> {
        let index = self.index_of(dev)?;
        let board = &mut self.boards[index].board;
        let way = WAYS.get(usize::from(way)).map_or(Way::default(), |w| w.0);
        if board.way != way {
            board.way = way;
            board.forget_shown();
        }
        Ok(())
    }

    fn take_write_times(&mut self) -> Vec<Duration> {
        self.trace.take_times()
    }

    fn traffic(&self) -> Vec<String> {
        self.trace.lines()
    }
}
