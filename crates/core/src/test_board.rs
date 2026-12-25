//! What the keyboard test (`board_test`) asks of a provider whose boards a user has to try first
//! ([`crate::Provider::test_board`]). The questions and the report are the daemon's; the facts about the protocol come
//! from here. Nothing returned may hold a serial number or a device path: it goes into a report that the user sends
//! to somebody else.

use std::time::Duration;

use crate::provider::{DeviceId, ProviderError};

/// What a board said about itself in one reading. Reading changes nothing on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardReading {
    /// The text the board calls itself, verbatim; `None` when it did not answer.
    pub model_text: Option<String>,
    /// That text names the model this provider's layout and protocol are for. Its lights are written only then.
    pub known_model: bool,
    pub firmware: Option<String>,
    /// The board's own lighting setting in one line; `None` when it did not answer.
    pub lighting: Option<String>,
    /// Which saved or live colour set the board's custom mode shows; `None` when it did not say or has no sets. It
    /// shows nothing in another mode, so it is not part of [`Self::lighting`].
    pub selected_set: Option<u8>,
    /// One entry per colour set saved in the board, as raw bytes; `None` when it could not be read whole.
    pub stored: Vec<Option<Vec<u8>>>,
    /// Anything else worth a line of the report, such as a read with no reply.
    pub notes: Vec<String>,
}

pub trait TestBoard {
    /// Lines about the USB device. Sends nothing to the board.
    fn describe(&mut self, dev: &DeviceId) -> Result<Vec<String>, ProviderError>;

    /// Asks the board what it is, how it is lit and which colours are saved in it.
    fn read(&mut self, dev: &DeviceId) -> Result<BoardReading, ProviderError>;

    /// The ways this provider can put a frame on the board, named for the report. The first is the default; the test
    /// tries the next one when nothing lights.
    fn ways(&self) -> &'static [&'static str];

    /// Which of [`Self::ways`] frames use from here on. Sends nothing by itself.
    fn set_way(&mut self, dev: &DeviceId, way: u8) -> Result<(), ProviderError>;

    /// How long each single write to the board took since the last call.
    fn take_write_times(&mut self) -> Vec<Duration>;

    /// The bytes of the first exchange of each kind since the provider was made, one line each.
    fn traffic(&self) -> Vec<String>;
}
