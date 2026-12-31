//! One board opened for light: every report and answer within its limit, and nothing more after one that was not.

use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use led_core::{AnswerBy, HidLink, HidPort, HidTurns};

use super::{claim::Claim, gate::Collection};

/// How long one report may take to go out.
const REPORT: Duration = Duration::from_millis(200);
/// How long all of one turn may take: a frame, or a run of questions.
const TURN: Duration = Duration::from_millis(500);
/// How long the answer is awaited to a question that may go without one.
const OPTIONAL: Duration = Duration::from_millis(200);
/// Between two reads of a feature report that does not hold the answer yet.
const AGAIN: Duration = Duration::from_millis(10);

/// One open interface, and the time as it tells it. An error of the kind `TimedOut` says that a limit was not kept.
pub(crate) trait Wire: Send + 'static {
    /// A time that only goes forward.
    fn now(&self) -> Duration;
    /// Drops the input reports that are queued.
    fn drain(&mut self, limit: Duration) -> io::Result<()>;
    /// Sends one report of the interface's length, the way it was opened for.
    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()>;
    /// The next input report, waited for `limit` at most. `None`: none came.
    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>>;
    /// The feature report `id` as the board has it now.
    fn feature(&mut self, id: u8, limit: Duration) -> io::Result<Vec<u8>>;
    /// Lets `time` go by, on this thread.
    fn sleep(&mut self, time: Duration);
}

/// A board as one plug-in: what is remembered of one that missed a deadline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Missing {
    path: String,
    usb: (u16, u16),
    arrived: u64,
}

impl Missing {
    pub fn of(collection: &Collection) -> Self {
        Self {
            path: collection.path.to_ascii_lowercase(),
            usb: collection.usb,
            arrived: collection.arrived,
        }
    }
}

/// The boards that missed a deadline and have not been seen to leave.
#[derive(Debug, Clone, Default)]
pub(crate) struct Missed(Arc<Mutex<Vec<Missing>>>);

impl Missed {
    fn list(&self) -> std::sync::MutexGuard<'_, Vec<Missing>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, board: Missing) {
        self.list().push(board);
    }

    /// Whether it missed, and has been there ever since.
    pub fn has(&self, board: &Missing) -> bool {
        self.list().contains(board)
    }

    /// Forgets the boards whose USB id no device plugged in has: those are gone for certain. One that left and came
    /// back between two looks, or beside another of its id, is told apart by its arrival. An interface that merely
    /// is not seen says nothing: a board that hangs may not show one.
    pub fn forget_gone(&self, devices: &[(u16, u16)]) {
        self.list().retain(|m| devices.contains(&m.usb));
    }
}

/// The open board. Its fields are dropped in this order: the interface is closed before it is given up.
pub(crate) struct Link<W> {
    wire: W,
    _claim: Claim,
    /// The length of a report that goes out.
    length: usize,
    answer: AnswerBy,
    /// When the turn under way has to be over.
    until: Duration,
    /// A transfer failed or was late: nothing more is sent or read.
    dead: bool,
    missed: Missed,
    name: Missing,
}

impl<W: Wire> Link<W> {
    pub fn new(
        wire: W,
        claim: Claim,
        length: usize,
        answer: AnswerBy,
        missed: Missed,
        name: Missing,
    ) -> Self {
        Self {
            wire,
            _claim: claim,
            length,
            answer,
            until: Duration::ZERO,
            dead: false,
            missed,
            name,
        }
    }

    /// Ends the link for a limit that was not kept, and keeps the board from being opened again.
    fn miss(&mut self) -> io::Error {
        self.dead = true;
        if !self.missed.has(&self.name) {
            log::warn!(
                "a keyboard did not answer in time, it is let alone until it is plugged in again"
            );
            self.missed.add(self.name.clone());
        }
        io::ErrorKind::TimedOut.into()
    }

    /// Runs one transfer, given what it may take: `most`, or what is left of the turn when that is less.
    fn run<T>(
        &mut self,
        most: Duration,
        transfer: impl FnOnce(&mut W, Duration) -> io::Result<T>,
    ) -> io::Result<T> {
        if self.dead {
            return Err(dead());
        }
        let left = self.until.checked_sub(self.wire.now());
        let Some(left) = left.filter(|l| !l.is_zero()) else {
            return Err(self.miss());
        };
        let done = transfer(&mut self.wire, left.min(most));
        if let Err(e) = &done {
            self.dead = true;
            if e.kind() == io::ErrorKind::TimedOut {
                self.miss();
            }
        }
        done
    }

    /// Sends a question, after what was queued before it: none of that is an answer to it. A feature report is not
    /// queued.
    fn put(&mut self, question: &[u8]) -> io::Result<()> {
        let report = self.filled(question)?;
        if self.answer == AnswerBy::Input {
            self.run(REPORT, W::drain)?;
        }
        self.run(REPORT, |wire, limit| wire.send(&report, limit))
    }

    /// Waits within the turn: what is left of it at most, and the next transfer is then a miss.
    fn pause(&mut self, time: Duration) -> io::Result<()> {
        self.run(time, |wire, time| {
            wire.sleep(time);
            Ok(())
        })
    }

    /// The answer to the question just sent, whose report id is `id`: the first report that `is_answer` takes.
    /// `None`: none came within `most`.
    fn answered(
        &mut self,
        id: u8,
        is_answer: &dyn Fn(&[u8]) -> bool,
        most: Duration,
    ) -> io::Result<Option<Vec<u8>>> {
        let until = self.wire.now() + most;
        if let AnswerBy::Feature { after } = self.answer {
            self.pause(after)?;
        }
        loop {
            // Asked every time: other reports can keep coming, each at once.
            let left = until.saturating_sub(self.wire.now());
            let report = match self.answer {
                AnswerBy::Input if left.is_zero() => return Ok(None),
                // The turn's limit holds here too: what is left of it may be less, and the next report is then a miss.
                AnswerBy::Input => self.run(left, W::receive)?,
                // Read once at least, however long the board needs before.
                AnswerBy::Feature { .. } => {
                    Some(self.run(REPORT, |wire, limit| wire.feature(id, limit))?)
                }
            };
            match report {
                Some(answer) if is_answer(&answer) => return Ok(Some(answer)),
                Some(_) => {}
                None => return Ok(None),
            }
            if self.answer != AnswerBy::Input {
                if self.wire.now() >= until {
                    return Ok(None);
                }
                self.pause(AGAIN)?;
            }
        }
    }

    /// `report` at the length of the interface.
    fn filled(&self, report: &[u8]) -> io::Result<Vec<u8>> {
        if report.is_empty() || report.len() > self.length {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut filled = report.to_vec();
        filled.resize(self.length, 0);
        Ok(filled)
    }
}

/// The error of a link that is used after it ended.
fn dead() -> io::Error {
    io::Error::new(
        io::ErrorKind::BrokenPipe,
        "the keyboard failed before, nothing more is sent on this link",
    )
}

impl<W: Wire> HidTurns for Link<W> {
    fn turn(&mut self, talk: &mut dyn FnMut(&mut dyn HidLink) -> io::Result<()>) -> io::Result<()> {
        if self.dead {
            return Err(dead());
        }
        self.until = self.wire.now() + TURN;
        let done = talk(self);
        // Also when the brand's code went on over a failed report.
        match done {
            Ok(()) if self.dead => Err(dead()),
            done => done,
        }
    }
}

impl<W: Wire> HidPort for Link<W> {
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>> {
        self.put(question)?;
        match self.answered(question[0], is_answer, TURN)? {
            Some(answer) => Ok(answer),
            None => Err(self.miss()),
        }
    }

    fn try_ask(
        &mut self,
        question: &[u8],
        is_answer: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<Option<Vec<u8>>> {
        self.put(question)?;
        self.answered(question[0], is_answer, OPTIONAL)
    }
}

impl<W: Wire> HidLink for Link<W> {
    fn send(&mut self, report: &[u8]) -> io::Result<()> {
        let report = self.filled(report)?;
        self.run(REPORT, |wire, limit| wire.send(&report, limit))
    }
}
