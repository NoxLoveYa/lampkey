//! One open keyboard: asking it things, putting colours on it, and giving it its own lighting back. An error means the
//! keyboard is gone or stuck; the caller drops it.

use std::{
    io, thread,
    time::{Duration, Instant},
};

use led_core::Rgb;

use crate::{
    link::{Location, Port},
    packet::{
        self, CMD_COLOURS, CMD_INFO, CUSTOM_MODE, FULL_BRIGHTNESS, Lighting, PAGE_SLOTS, PAGES,
        REPORT_ID, REPORT_LEN, Report, SavedSet,
    },
    slots::SLOTS,
    trace::{Kind, Trace},
};

/// The model this crate has the layout of. Another model on the same USB ids is listed, never written.
pub const MODEL: &str = "CK61USQMHMHEARGB";

/// How a frame gets onto the board. [`Way::Pages`]: only the colour pages, the last of which makes the keyboard show
/// them. [`Way::SwitchFirst`]: command 7 puts it in the custom mode before the first page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    #[default]
    Pages,
    SwitchFirst,
}

const WRITE_TIMEOUT: Duration = Duration::from_millis(200);
/// Wait for a reply to a question.
const REPLY_TIMEOUT: Duration = Duration::from_millis(150);
/// Wait for the reply to a page.
const PAGE_TIMEOUT: Duration = Duration::from_millis(30);
/// The keyboard starts a mode in its own time after command 7.
const MODE_START: Duration = Duration::from_millis(100);
/// All pages go out this often, so a page that got lost does not stay wrong.
const FULL_EVERY: Duration = Duration::from_secs(2);
/// Frames in a row without a reply after which a board that used to reply counts as stuck.
const SILENT_FRAMES: u32 = 30;
const SET_BYTES_PER_PAGE: usize = PAGE_SLOTS * 3;

type Data = [u8; REPORT_LEN - 1];

/// What is left to put back on a board: its own lighting, if we changed it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Changes {
    /// Read before the first change; `None` while nothing changed, or when the board did not say.
    original: Option<Lighting>,
    /// The colours of the saved set a board in its custom mode was showing.
    custom: Option<[Rgb; SLOTS]>,
    changed: bool,
    /// Command 7 was sent, so what we set is saved in the board and survives a replug.
    saved: bool,
}

impl Changes {
    pub fn saved_in_board(&self) -> bool {
        self.saved
    }
}

pub struct Board {
    pub at: Location,
    pub pid: u16,
    pub slug: &'static str,
    pub index: u32,
    port: Box<dyn Port>,
    /// The info text, verbatim.
    pub text: Option<String>,
    pub way: Way,
    pub changes: Changes,
    switched: bool,
    last: Option<[Rgb; SLOTS]>,
    all_sent: Instant,
    replied: bool,
    silent: u32,
}

impl Board {
    pub fn new(at: Location, pid: u16, port: Box<dyn Port>) -> Board {
        Board {
            at,
            pid,
            slug: "",
            index: 0,
            port,
            text: None,
            way: Way::default(),
            changes: Changes::default(),
            switched: false,
            last: None,
            all_sent: Instant::now(),
            replied: false,
            silent: 0,
        }
    }

    /// The model is the one the layout and protocol here are for.
    pub fn known(&self) -> bool {
        self.text.as_deref().and_then(packet::model_of) == Some(MODEL)
    }

    fn send(&mut self, trace: &mut Trace, kind: Kind, report: &Report) -> io::Result<()> {
        trace.sent(kind, report.bytes());
        let start = Instant::now();
        let sent = self.port.write(report, WRITE_TIMEOUT);
        trace.wrote_in(start.elapsed());
        sent
    }

    /// The next report that `wanted` takes, without its id.
    fn reply(
        &mut self,
        trace: &mut Trace,
        kind: Kind,
        timeout: Duration,
        wanted: impl Fn(&Data) -> bool,
    ) -> io::Result<Option<Data>> {
        let end = Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let mut report = [0; REPORT_LEN];
            if left.is_zero() || !self.port.read(&mut report, left)? {
                return Ok(None);
            }
            if report[0] != REPORT_ID {
                continue;
            }
            let mut data = [0; REPORT_LEN - 1];
            data.copy_from_slice(&report[1..]);
            if wanted(&data) {
                trace.received(kind, &report);
                return Ok(Some(data));
            }
        }
    }

    /// Sends `report` up to twice until `wanted` takes a reply.
    fn ask(
        &mut self,
        trace: &mut Trace,
        kind: Kind,
        report: &Report,
        wanted: impl Fn(&Data) -> bool + Copy,
    ) -> io::Result<Option<Data>> {
        for _ in 0..2 {
            self.port.flush();
            self.send(trace, kind, report)?;
            if let Some(data) = self.reply(trace, kind, REPLY_TIMEOUT, wanted)? {
                return Ok(Some(data));
            }
            trace.unanswered(kind);
        }
        Ok(None)
    }

    /// Reads the info text; `text` is `None` when the board did not answer.
    pub fn identify(&mut self, trace: &mut Trace) -> io::Result<()> {
        // The command has two replies; the other one is the build date.
        let data = self.ask(trace, Kind::Info, &Report::info(), |d| {
            d[0] == CMD_INFO && packet::info_text(d).is_some()
        })?;
        self.text = data.and_then(|d| packet::info_text(&d));
        Ok(())
    }

    pub fn lighting(&mut self, trace: &mut Trace) -> io::Result<Option<Lighting>> {
        let report = Report::read_lighting();
        let data = self.ask(trace, Kind::ReadLighting, &report, |d| {
            Lighting::parse(d).is_some()
        })?;
        Ok(data.and_then(|d| Lighting::parse(&d)))
    }

    /// The number of the colour set the custom mode shows.
    pub fn current_set(&mut self, trace: &mut Trace) -> io::Result<Option<u8>> {
        let report = Report::read_current_set();
        let data = self.ask(trace, Kind::ReadCurrentSet, &report, |d| {
            d[0] == CMD_COLOURS && d[1] < 3
        })?;
        Ok(data.map(|d| d[1]))
    }

    /// A saved colour set, all pages or nothing. The keyboard can drop replies that follow each other, so the pages
    /// of up to three readings are put together.
    pub fn saved_set(&mut self, trace: &mut Trace, set: SavedSet) -> io::Result<Option<Vec<u8>>> {
        let code = set.read_code();
        let report = Report::read_set(set);
        let mut pages: [Option<Vec<u8>>; PAGES] = Default::default();
        for _ in 0..3 {
            self.port.flush();
            self.send(trace, Kind::ReadSet, &report)?;
            while pages.iter().any(Option::is_none) {
                let wanted = |d: &Data| d[0] == CMD_COLOURS && d[1] == code;
                let Some(data) = self.reply(trace, Kind::ReadSet, REPLY_TIMEOUT, wanted)? else {
                    trace.unanswered(Kind::ReadSet);
                    break;
                };
                let len = usize::from(data[4]).min(SET_BYTES_PER_PAGE);
                if let Some(page) = pages.get_mut(usize::from(data[3])) {
                    *page = Some(data[5..5 + len].to_vec());
                }
            }
            if pages.iter().all(Option::is_some) {
                return Ok(Some(pages.into_iter().flatten().flatten().collect()));
            }
        }
        Ok(None)
    }

    /// What the custom mode shows, when that is a saved set.
    fn custom_colours(&mut self, trace: &mut Trace) -> io::Result<Option<[Rgb; SLOTS]>> {
        let set = match self.current_set(trace)? {
            Some(0) => SavedSet::Zero,
            Some(1) => SavedSet::One,
            _ => return Ok(None),
        };
        Ok(self.saved_set(trace, set)?.map(|bytes| {
            let mut colours = [Rgb::BLACK; SLOTS];
            for (to, c) in colours.iter_mut().zip(bytes.as_chunks::<3>().0) {
                *to = Rgb::new(c[0], c[1], c[2]);
            }
            colours
        }))
    }

    /// Before the first change: remembers the lighting, and for [`Way::SwitchFirst`] switches the mode.
    fn prepare(&mut self, trace: &mut Trace) -> io::Result<()> {
        if !self.changes.changed {
            self.changes.original = self.lighting(trace)?;
            if self.changes.original.is_some_and(|l| l.mode == CUSTOM_MODE) {
                self.changes.custom = self.custom_colours(trace)?;
            }
            self.changes.changed = true;
        }
        // Without the original there would be nothing to put back, and command 7 is saved in the board. One in its
        // custom mode started that mode itself, and command 7 would save our colour set as the selected one.
        if self.way == Way::SwitchFirst
            && !self.switched
            && let Some(original) = self.changes.original
            && original.mode != CUSTOM_MODE
        {
            let custom = Lighting {
                mode: CUSTOM_MODE,
                brightness: FULL_BRIGHTNESS,
                off: 0,
                ..original
            };
            self.send(trace, Kind::SetLighting, &Report::set_lighting(&custom))?;
            self.changes.saved = true;
            self.switched = true;
            self.last = None;
            thread::sleep(MODE_START);
        }
        Ok(())
    }

    /// Puts the colours on the board, if it is the known model and they are not what it shows.
    pub fn show(&mut self, trace: &mut Trace, colours: &[Rgb; SLOTS]) -> io::Result<()> {
        if !self.known() || self.last.as_ref() == Some(colours) {
            return Ok(());
        }
        self.prepare(trace)?;
        let before = self
            .last
            .take()
            .filter(|_| self.all_sent.elapsed() < FULL_EVERY);
        if before.is_none() {
            self.all_sent = Instant::now();
        }
        self.port.flush();
        let mut waiting = true;
        for page in 0..PAGES {
            let slots = page * PAGE_SLOTS..SLOTS.min((page + 1) * PAGE_SLOTS);
            // The last page always goes: it makes the keyboard show what it was sent.
            if page + 1 < PAGES
                && before
                    .as_ref()
                    .is_some_and(|b| b[slots.clone()] == colours[slots])
            {
                continue;
            }
            self.send(trace, Kind::Page, &Report::page(page, colours))?;
            if waiting {
                let answered = |d: &Data| Report::is_page_reply(d);
                waiting = self
                    .reply(trace, Kind::Page, PAGE_TIMEOUT, answered)?
                    .is_some();
                if !waiting {
                    trace.unanswered(Kind::Page);
                }
            }
        }
        self.last = Some(*colours);
        if waiting {
            (self.replied, self.silent) = (true, 0);
        } else {
            self.silent += 1;
            if self.replied && self.silent >= SILENT_FRAMES {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(())
    }

    /// Sends the next frame whole, and switches the mode again if the way asks for it.
    pub fn forget_shown(&mut self) {
        self.last = None;
        self.switched = false;
    }

    /// Gives the board its own lighting back with one command 7, if we changed anything. A board that was in its
    /// custom mode never gets command 7, which would save our colour set as the selected one: it is shown the colours
    /// of its own set as live colours, and a replug selects that set again.
    pub fn restore(&mut self, trace: &mut Trace) -> io::Result<()> {
        if !self.changes.changed {
            return Ok(());
        }
        match (self.changes.original, self.changes.custom) {
            (Some(original), _) if original.mode != CUSTOM_MODE => {
                self.send(trace, Kind::SetLighting, &Report::set_lighting(&original))?;
            }
            (_, Some(colours)) => self.show(trace, &colours)?,
            _ => {}
        }
        self.changes = Changes::default();
        self.forget_shown();
        Ok(())
    }
}
