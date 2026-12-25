//! The keyboard test: a tester with a board nobody here owns answers a few questions while the daemon lights it, and
//! the answers come back as one text report. The daemon runs it, words the report and keeps it on disk; the GUI shows
//! the steps and helps the user send the report. Nothing is sent by the app itself.

use serde::{Deserialize, Serialize};

use crate::{color::Rgb, key::KeyId};

/// Whether a board still needs the test. Only boards of a provider that asks for it have one (`DeviceEntry::test`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TestStatus {
    /// Never tested here: the GUI opens the test by itself when it starts. The daemon leaves the lighting alone.
    New,
    /// The user put it off: the GUI offers it, but does not open it. The lighting is still left alone.
    Later,
    /// Tested, and its lights work: led-setter drives it like any other board.
    Passed,
    /// Tested, and its lights do not work or are not safe to drive. The lighting is left alone.
    Failed,
}

impl TestStatus {
    pub fn may_light(self) -> bool {
        self == TestStatus::Passed
    }
}

/// How the user answers [`TestStep::Key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyAsk {
    /// "Press the key that is lit": [`TestAnswer::Pressed`] or [`TestAnswer::Nothing`].
    Press,
    /// A key whose press Windows keeps or never sees (Windows keys, Fn). "Is this key lit?": `Yes`, `Other` (another
    /// key is lit) or `Nothing`.
    Look,
}

/// What the board shows now and what the user is asked about it. A step also says which answers it takes; any other
/// answer is refused with `Response::Error`, except [`TestAnswer::Stop`], which every step takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestStep {
    /// Before anything is sent to the board: what will happen. Answers: `Yes` (begin).
    Intro,
    /// The daemon reads the board (model, firmware, lighting) and checks that its colours are not saved in it.
    /// No question; the next step arrives as an event.
    Reading,
    /// Every key has this colour (pure red, green or blue). Answers: `Yes`, `Some` (only a part is lit), `Other`
    /// (another colour), `Nothing`.
    Solid { color: Rgb },
    /// Only `key` is lit. `n` counts from 1 up to `of`.
    Key {
        key: KeyId,
        n: u16,
        of: u16,
        ask: KeyAsk,
    },
    /// A colour wave runs over the board while the user types. Answers: `Yes` (smooth), `Some` (it moves with jerks or
    /// flickers), `Nothing`.
    Moving,
    /// Asked right after `Moving`, the wave still running. "Did every letter you typed arrive once?" Answers: `Yes`,
    /// `Other`.
    Typing,
    /// One still colour, held for `seconds` with nothing sent. No question until then; `Steady` follows as an event.
    Holding { color: Rgb, seconds: u16 },
    /// "Did the colour stay the whole time?" Answers: `Yes`, `Other`.
    Steady { color: Rgb },
    /// The board has its own lighting back. The user unplugs it and plugs it in again. No answer: the daemon sees both
    /// and `Restored` follows as an event. `unplugged` turns true in between.
    Replug { unplugged: bool },
    /// "Does the keyboard light up as it did before the test?" Answers: `Yes`, `Other`, `Nothing`.
    Restored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestAnswer {
    Yes,
    Some,
    Other,
    Nothing,
    Pressed(KeyId),
    /// End here: the report holds what is known so far.
    Stop,
}

/// Where the test is. Reply to `StartBoardTest` and `BoardTestAnswer`, and `Event::BoardTest` for a step that comes by
/// itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardTestState {
    /// `step_no` of `steps` is the stage for a progress line: all keys of [`TestStep::Key`] are one stage.
    Step {
        step: TestStep,
        step_no: u8,
        steps: u8,
        /// Grows with every new state of a daemon run. Replies and events travel in separate queues, so an event can
        /// arrive after the reply that replaced it: the GUI drops a step with a lower `seq` than the one it shows.
        seq: u32,
    },
    Done(Box<TestReport>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TestOutcome {
    /// Everything worked. The board is `Passed`.
    Works,
    /// The lights can be driven, but something was off (a key, a colour, the motion). The board is `Passed`.
    Partly,
    /// The lights do not work. The board is `Failed`.
    NoLight,
    /// The board is not the model the provider knows: nothing was sent to its lights. The board is `Failed`.
    OtherModel,
    /// Colours ended up in the keyboard's own memory, so the test stopped. The board is `Failed`.
    NotSafe,
    /// The user stopped, or the board went away. The board is `Later`.
    Stopped,
}

/// The result, for the last page of the test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestReport {
    pub outcome: TestOutcome,
    /// One line for a title, e.g. `QK61 HE Phantom, firmware 3.22: works, 2 keys differ`.
    pub summary: String,
    /// What did not work, one short plain sentence each. Empty when everything did.
    pub findings: Vec<String>,
    /// The whole report, plain text: what to copy and send. No serial number, no user name, no path.
    pub text: String,
    /// The same text as a file in the logs folder (absolute path); `None` when it could not be written.
    pub file: Option<String>,
}
