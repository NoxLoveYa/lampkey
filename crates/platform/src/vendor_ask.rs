//! Asks a keyboard something on a HID interface of its vendor (`led_core::HidPort`): one feature report out, input
//! reports in until the answer is among them.
//!
//! Nothing is sent but to a listed board (`VendorHid::boards`) that is the only one of its model plugged in, on the one
//! collection with the shape expected. One thread asks for the whole process, so one question is on the wire at a time;
//! every wait has a deadline, and a question whose `Pending` was dropped is sent no more. The interface is opened for
//! one exchange, shared, so the vendor's own programs keep working, and then closed. One that this process has open for
//! light (`crate::hid`) is not asked.

use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use led_core::{HidPort, VendorHid};

use crate::hid::claim::{Use, claim};

mod queue;
#[cfg(windows)]
mod windows;

pub use queue::ask_board;

/// How long the answer to one question may take.
const ANSWER: Duration = Duration::from_millis(500);
/// How long all the questions of one exchange may take.
const EXCHANGE: Duration = Duration::from_secs(2);
/// After a question without an answer: when no report has come for this long, the late one is not expected any more.
const QUIET: Duration = Duration::from_millis(300);
/// How long that quiet is waited for.
const SETTLE: Duration = Duration::from_secs(1);

/// One open vendor interface, and the time as it tells it.
pub trait Wire {
    /// A time that only goes forward.
    fn now(&self) -> Duration;
    /// Drops the input reports that are queued.
    fn drain(&mut self) -> io::Result<()>;
    /// Sends a feature report, waiting `limit` at most.
    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()>;
    /// The next input report, waited for `limit` at most. `None`: none came.
    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>>;
}

/// The HID devices of the system.
pub trait Bus {
    type Wire: Wire;
    /// The USB ids of the devices plugged in, one for each device.
    fn devices(&self) -> io::Result<Vec<(u16, u16)>>;
    /// The HID collections of the devices with these ids, as far as they can be looked at.
    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>>;
    fn open(&self, collection: &Collection) -> io::Result<Self::Wire>;
}

/// A HID collection that is present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub path: String,
    pub usb: (u16, u16),
    pub usage_page: u16,
    pub usage: u16,
    pub input_report: u16,
    pub feature_report: u16,
}

/// The paths that left a question unanswered and have not been quiet since.
#[derive(Default)]
pub struct Unsettled(Vec<String>);

/// Puts the questions of `read` to the board that `board` names (see `VendorHid::ids_of`), all on one path. Blocks,
/// for a few seconds at most.
pub fn exchange<B: Bus, T>(
    bus: &B,
    unsettled: &mut Unsettled,
    hid: &VendorHid,
    board: (u16, u16),
    called_off: &AtomicBool,
    read: fn(&mut dyn HidPort) -> io::Result<T>,
) -> io::Result<T> {
    go_on(called_off)?;
    let collection = only_one(bus, hid, board)?;
    // Not while it is open for light. Held until the wire is closed.
    let _claim = claim(&collection.path, Use::Question)?;
    let wire = bus.open(&collection)?;
    let mut session = Session {
        until: wire.now() + EXCHANGE,
        wire,
        feature: hid.feature_report.into(),
        called_off,
        unanswered: false,
    };
    let path = collection.path;
    if unsettled.0.contains(&path) {
        if !session.settle()? {
            return Err(io::Error::other("late answers are still coming"));
        }
        unsettled.0.retain(|p| p != &path);
    }
    let out = read(&mut session);
    // The late answer must not pass for that of the next question.
    if session.unanswered && !matches!(session.settle(), Ok(true)) {
        unsettled.0.push(path);
    }
    out
}

/// The collection to ask. An error unless exactly one board of the model is plugged in, with one such collection.
fn only_one<B: Bus>(bus: &B, hid: &VendorHid, board: (u16, u16)) -> io::Result<Collection> {
    let unknown = |why: String| io::Error::new(io::ErrorKind::NotFound, why);
    let ids = hid.ids_of(board);
    if ids.is_empty() {
        return Err(unknown("not a board that may be asked".into()));
    }
    let devices = bus.devices()?;
    let boards = devices.iter().filter(|id| ids.contains(id)).count();
    if boards != 1 {
        return Err(unknown(format!("{boards} boards of this model")));
    }
    let mut found = bus.collections(&ids)?;
    found.retain(|c| {
        ids.contains(&c.usb)
            && (c.usage_page, c.usage) == (hid.usage_page, hid.usage)
            && (c.input_report, c.feature_report) == (hid.input_report, hid.feature_report)
    });
    match (found.pop(), found.is_empty()) {
        (Some(collection), true) => Ok(collection),
        (None, _) => Err(unknown("no interface of the expected shape".into())),
        (Some(_), false) => Err(unknown("more than one interface to ask".into())),
    }
}

fn go_on(called_off: &AtomicBool) -> io::Result<()> {
    if called_off.load(Ordering::SeqCst) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "called off"));
    }
    Ok(())
}

/// The questions of one exchange.
struct Session<'a, W> {
    wire: W,
    /// The length of a feature report.
    feature: usize,
    /// When the whole exchange has to be over.
    until: Duration,
    called_off: &'a AtomicBool,
    /// A question went without an answer, which may still come.
    unanswered: bool,
}

impl<W: Wire> Session<'_, W> {
    /// What is left until `end`; an error when nothing is.
    fn left(&self, end: Duration) -> io::Result<Duration> {
        let left = end.checked_sub(self.wire.now());
        left.filter(|l| !l.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }

    fn send_and_receive(
        &mut self,
        report: &[u8],
        end: Duration,
        is_answer: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<Vec<u8>> {
        self.wire.send(report, self.left(end)?)?;
        loop {
            // Asked every time: other reports can keep coming, each at once.
            let left = self.left(end)?;
            match self.wire.receive(left)? {
                Some(report) if is_answer(&report) => return Ok(report),
                Some(_) => {}
                None => return Err(io::ErrorKind::TimedOut.into()),
            }
        }
    }

    /// Waits until no report has come for [`QUIET`]. `false`: they kept coming for [`SETTLE`].
    fn settle(&mut self) -> io::Result<bool> {
        let end = self.wire.now() + SETTLE;
        while self.wire.now() < end {
            if self.wire.receive(QUIET)?.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl<W: Wire> HidPort for Session<'_, W> {
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>> {
        if question.len() > self.feature {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut report = question.to_vec();
        report.resize(self.feature, 0);
        self.left(self.until)?;
        // What came before the question is no answer to it.
        self.wire.drain()?;
        // Right before the report goes out.
        go_on(self.called_off)?;
        let end = self.until.min(self.wire.now() + ANSWER);
        let answer = self.send_and_receive(&report, end, is_answer);
        if matches!(&answer, Err(e) if e.kind() == io::ErrorKind::TimedOut) {
            self.unanswered = true;
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use led_core::AppId;

    use super::*;

    const BOARD: (u16, u16) = (0x1234, 0x0010);
    const HID: VendorHid = VendorHid {
        usage_page: 0xFF00,
        usage: 1,
        input_report: 16,
        feature_report: 8,
        boards: &[AppId {
            usb: BOARD,
            model: BOARD,
        }],
    };

    /// What the board of a test does; the time only goes on as the wire says.
    #[derive(Default)]
    struct State {
        now: Cell<Duration>,
        sent: Cell<usize>,
        /// Every report comes after this long: none at `None`.
        reports: Cell<Option<Duration>>,
        /// Set as the first question is sent.
        call_off: Cell<bool>,
        called_off: AtomicBool,
    }

    struct Fake(Rc<State>);

    impl Wire for Fake {
        fn now(&self) -> Duration {
            self.0.now.get()
        }

        fn drain(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn send(&mut self, _: &[u8], _: Duration) -> io::Result<()> {
            self.0.sent.set(self.0.sent.get() + 1);
            if self.0.call_off.get() {
                self.0.called_off.store(true, Ordering::SeqCst);
            }
            Ok(())
        }

        fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
            let report = self.0.reports.get().filter(|&after| after <= limit);
            self.0.now.set(self.now() + report.unwrap_or(limit));
            Ok(report.map(|_| vec![0; 16]))
        }
    }

    impl Bus for Rc<State> {
        type Wire = Fake;

        fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
            Ok(vec![BOARD])
        }

        fn collections(&self, _: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
            Ok(vec![Collection {
                path: "board".into(),
                usb: BOARD,
                usage_page: HID.usage_page,
                usage: HID.usage,
                input_report: HID.input_report,
                feature_report: HID.feature_report,
            }])
        }

        fn open(&self, _: &Collection) -> io::Result<Fake> {
            Ok(Fake(Rc::clone(self)))
        }
    }

    fn run(
        state: &Rc<State>,
        unsettled: &mut Unsettled,
        read: fn(&mut dyn HidPort) -> io::Result<()>,
    ) -> Option<io::ErrorKind> {
        let out = exchange(state, unsettled, &HID, BOARD, &state.called_off, read);
        out.err().map(|e| e.kind())
    }

    /// One question, whose answer never comes.
    fn unanswered(port: &mut dyn HidPort) -> io::Result<()> {
        port.ask(&[1], &|_| false).map(drop)
    }

    /// Questions without end, each answered by the next report.
    fn endless(port: &mut dyn HidPort) -> io::Result<()> {
        loop {
            port.ask(&[1], &|_| true)?;
        }
    }

    #[test]
    fn a_stream_of_other_reports_passes_no_deadline() {
        let state = Rc::new(State::default());
        state.reports.set(Some(Duration::from_millis(1)));
        let mut unsettled = Unsettled::default();
        let timed_out = Some(io::ErrorKind::TimedOut);
        assert_eq!(run(&state, &mut unsettled, unanswered), timed_out);
        assert_eq!(state.now.get(), ANSWER + SETTLE, "and no quiet either");

        // While late answers may come, nothing is asked of that interface.
        assert_eq!(
            run(&state, &mut unsettled, unanswered),
            Some(io::ErrorKind::Other)
        );
        assert_eq!(state.sent.get(), 1);

        state.reports.set(None);
        assert_eq!(run(&state, &mut unsettled, unanswered), timed_out);
        assert_eq!(state.sent.get(), 2, "quiet, so it is asked again");
        assert!(unsettled.0.is_empty());
    }

    #[test]
    fn all_questions_of_an_exchange_share_one_deadline() {
        let state = Rc::new(State::default());
        state.reports.set(Some(Duration::from_millis(100)));
        let out = run(&state, &mut Unsettled::default(), endless);
        assert_eq!(out, Some(io::ErrorKind::TimedOut));
        assert_eq!(state.sent.get(), 20);
    }

    #[test]
    fn a_question_called_off_is_sent_no_more() {
        let state = Rc::new(State::default());
        state.reports.set(Some(Duration::from_millis(1)));
        state.call_off.set(true);
        let out = run(&state, &mut Unsettled::default(), endless);
        assert_eq!(out, Some(io::ErrorKind::Interrupted));
        assert_eq!(state.sent.get(), 1);
    }
}
