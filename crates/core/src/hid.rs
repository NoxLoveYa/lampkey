//! The HID interfaces of a vendor's boards: which boards may be sent anything on them, how a board is asked, and how
//! one without a vendor library is sent light. `platform` implements the traits and keeps the rules about which
//! interface is opened, how long anything may take and who may write (`platform::hid`).

use std::{fmt, io, time::Duration};

/// A HID interface of a vendor that answers questions.
pub trait HidPort {
    /// Sends `question` (the report id in front) and gives the first report that `is_answer` takes, the report id in
    /// front. It goes as a feature report, and the answer is an input report, as `ReadFile` returns it. A board opened
    /// for light is sent it the way light goes ([`SendBy`]) and answers as its [`AnswerBy`] says: where that is a
    /// feature report, it is read again while `is_answer` does not take it, as it still holds an earlier answer.
    /// Other programs' answers arrive too: `is_answer` must tell them apart.
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>>;

    /// [`Self::ask`] for a question that a board may leave unanswered. On a board opened for light, `None` when no
    /// answer came within 200 ms, and the link goes on; that wait is part of the turn's time each time. Elsewhere an
    /// unanswered one is an error as in `ask`.
    fn try_ask(
        &mut self,
        question: &[u8],
        is_answer: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<Option<Vec<u8>>> {
        self.ask(question, is_answer).map(Some)
    }
}

/// Where a vendor's boards take questions, and the only boards that are ever sent one.
#[derive(Debug, Clone, Copy)]
pub struct VendorHid {
    /// Usage page and usage of the interface's top-level collection.
    pub usage_page: u16,
    pub usage: u16,
    /// The lengths of its reports as Windows counts them, the report id included.
    pub input_report: u16,
    pub feature_report: u16,
    pub boards: &'static [AppId],
}

/// A USB id `(vid, pid)` that a board has while it runs its application, never while its firmware is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppId {
    pub usb: (u16, u16),
    /// The id of the model (`DeviceInfo::usb`), the same in every mode of a board.
    pub model: (u16, u16),
}

impl VendorHid {
    /// Every id of the boards of the model that `usb` names (the model's own id, or one of its boards'). None: nothing
    /// may be sent to what `usb` names.
    pub fn ids_of(&self, usb: (u16, u16)) -> Vec<(u16, u16)> {
        let listed = self.boards.iter().find(|b| b.usb == usb);
        let model = listed.map_or(usb, |b| b.model);
        let of_model = self.boards.iter().filter(|b| b.model == model);
        of_model.map(|b| b.usb).collect()
    }
}

/// How the reports of light, and the questions about it, go out on an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendBy {
    /// Feature reports, of [`VendorHid::feature_report`] bytes.
    Feature,
    /// Output reports of `report` bytes, the report id included.
    Output { report: u16 },
}

/// How a board opened for light answers a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerBy {
    /// With its next input report.
    Input,
    /// With the feature report of the question's report id, [`VendorHid::feature_report`] bytes of it, not read before
    /// `after` has passed since the question. Until the board has made its answer that report holds the question or the
    /// answer before. `is_answer` must not take the question, and it cannot tell the answer before from the new one
    /// where both answer the same question: `after` has to be long enough for that. It is part of the turn's time.
    Feature { after: Duration },
}

/// The interface on which a vendor's boards are sent light. Only the ids of `hid.boards` are ever opened, each exactly
/// as listed, and only an interface whose usage page, usage and report lengths are all those given here.
#[derive(Debug, Clone, Copy)]
pub struct LightHid {
    pub hid: VendorHid,
    pub send: SendBy,
    pub answer: AnswerBy,
}

/// A board that is there, with an interface that may be opened for light.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidBoard {
    pub app: AppId,
    pub id: BoardId,
    /// When it was plugged in: a later value after each replug. 0 where the system does not say.
    pub arrived: u64,
}

/// Which of the boards of a [`HidBus`] this is: two boards of one model have two, and a board keeps its own while it
/// stays plugged in.
///
/// Windows makes it from the board's serial number, if the USB device has one, else from the port it is in. So after a
/// replug it is expected to be the same with a serial number, and without one only in the same port: boards without one
/// that change ports change ids, and two that swap ports swap them. It can hold the serial number, so it is never shown
/// and never stored.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoardId(String);

impl BoardId {
    /// For a [`HidBus`]: `of` names one interface among those that are present.
    pub fn new(of: &str) -> Self {
        Self(of.to_ascii_lowercase())
    }
}

impl fmt::Debug for BoardId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BoardId(..)")
    }
}

/// A board that may be sent light: what a brand writes its frames with.
pub trait HidLink: HidPort {
    /// Sends one report (the report id in front), filled up with zeros to the length of the interface. A longer one is
    /// refused.
    fn send(&mut self, report: &[u8]) -> io::Result<()>;
}

/// The boards without a vendor library. What a brand gets to reach them.
pub trait HidBus: Sync {
    /// The boards of `hid` that are there and can be opened, in the order of their ids. Sends nothing. A board whose
    /// interface cannot be told apart is left out, with every other of its USB id.
    fn boards(&self, hid: &LightHid) -> io::Result<Vec<HidBoard>>;

    /// Whether the interface of `board` is still there, as plugged in then: also one that [`Self::boards`] leaves out
    /// because another board of its USB id cannot be told apart yet. Sends nothing.
    fn still_there(&self, hid: &LightHid, board: &HidBoard) -> io::Result<bool>;

    /// Opens `board` for light, to be asked first. An error while it is open already, here or for questions, and after
    /// it missed a deadline until it has been plugged in again.
    fn open(&self, hid: &LightHid, board: &HidBoard) -> io::Result<HidAsking>;
}

/// One opened board, as `platform` or a test's stand-in has it: what [`HidAsking`] and [`HidLight`] are made of.
pub trait HidTurns: Send {
    /// Lends the board to `talk`. All that is sent and awaited in it has one limit of time together, and after a
    /// report or an answer that did not come in time the board is let alone for good.
    fn turn(&mut self, talk: &mut dyn FnMut(&mut dyn HidLink) -> io::Result<()>) -> io::Result<()>;
}

/// A board opened for light that has not been recognised yet: it can only be asked. Dropping it closes the board.
///
/// A question is a report too. Nothing but the brand's code says that what it asks changes nothing on the board.
pub struct HidAsking(Box<dyn HidTurns>);

impl HidAsking {
    pub fn new(board: Box<dyn HidTurns>) -> Self {
        Self(board)
    }

    /// One turn of questions.
    pub fn ask<T>(
        &mut self,
        talk: impl FnOnce(&mut dyn HidPort) -> io::Result<T>,
    ) -> io::Result<T> {
        turn(&mut *self.0, |link| talk(link))
    }

    /// The board has said what it is, and may be sent light from here on.
    pub fn known(self) -> HidLight {
        HidLight(self.0)
    }
}

/// A recognised board. Dropping it closes the board.
pub struct HidLight(Box<dyn HidTurns>);

impl HidLight {
    /// One frame, or whatever else is written at once: `show` sends and asks, within one limit of time.
    pub fn frame<T>(
        &mut self,
        show: impl FnOnce(&mut dyn HidLink) -> io::Result<T>,
    ) -> io::Result<T> {
        turn(&mut *self.0, show)
    }
}

/// [`HidTurns::turn`] with what `talk` gives back.
fn turn<T>(
    board: &mut dyn HidTurns,
    talk: impl FnOnce(&mut dyn HidLink) -> io::Result<T>,
) -> io::Result<T> {
    let mut talk = Some(talk);
    let mut out = None;
    board.turn(&mut |link| {
        if let Some(talk) = talk.take() {
            out = Some(talk(link)?);
        }
        Ok(())
    })?;
    out.ok_or_else(|| io::Error::other("the board was not lent"))
}
