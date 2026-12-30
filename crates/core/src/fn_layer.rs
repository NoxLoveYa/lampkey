//! What the `Fn` layer of a keyboard holds and what its keys are set to, for the ones that can be asked.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
};

use crate::Rgb;

/// How a key of the layer is lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnLight {
    /// The colour the user gave it in the vendor's app.
    Colour(Rgb),
    /// The keyboard keeps no colours for its layers: the colour comes from what the key does.
    Use(FnUse),
}

/// What a key does while `Fn` is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FnUse {
    /// `F1` to `F24`.
    Function,
    /// Home, End, Page Up, Page Down, the mouse.
    Navigate,
    /// The arrows, and `Fn` itself.
    Arrow,
    /// A profile or mode of the keyboard.
    Profile,
    Media,
    Volume,
    Brightness,
    /// A symbol or an emoji.
    Text,
    /// Locks keys.
    Lock,
    /// Any other key: Delete, Print Screen, a letter.
    Other,
}

/// The keys to light while `Fn` is held, by matrix cell `(row, col)` as in [`crate::KeyDef::matrix`]. Where the user
/// chooses the colours, those with one; none at all means that `Fn` changes no light. Elsewhere, those that do
/// something else than without `Fn`.
pub type FnLayer = Vec<((u8, u8), FnLight)>;

/// What a key is set to do without `Fn`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyUse {
    /// The key of the HID keyboard page with this usage.
    Key(u8),
    /// Something else, with a short, fixed name for it: nothing of what a key is bound to is kept as text.
    Named(&'static str),
}

/// The keys as the user has set them, by matrix cell. One that is bound to nothing of its own, which leaves it as it is
/// on the layer below, is left out.
pub type KeyMap = Vec<((u8, u8), KeyUse)>;

/// What the keys of a board do in the profile it is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySetup {
    /// The active profile, as `FnInterface::read_profile` gives it.
    pub profile: u32,
    pub keys: KeyMap,
    /// What they do while `Fn` is held; one that is not here does what it does without.
    pub with_fn: KeyMap,
}

/// A HID interface of a vendor that answers questions.
pub trait HidPort {
    /// Sends `question` as a feature report (the report id in front) and gives the first input report, as `ReadFile`
    /// returns it, that `is_answer` takes. Other programs' answers arrive too: `is_answer` must tell them apart.
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>>;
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

/// An answer that is on its way from a board. Dropping it calls the question off: nothing more is sent for it.
#[derive(Debug)]
pub struct Pending<T> {
    answer: Receiver<T>,
    called_off: Arc<AtomicBool>,
}

impl<T> Pending<T> {
    /// For the one who asks: where the answer goes, what says that nobody waits any more, and what waits.
    pub fn channel() -> (Sender<T>, Arc<AtomicBool>, Self) {
        let (tx, answer) = mpsc::channel();
        let called_off = Arc::new(AtomicBool::new(false));
        let pending = Self {
            answer,
            called_off: Arc::clone(&called_off),
        };
        (tx, called_off, pending)
    }

    /// `Disconnected`: there will be no answer.
    pub fn try_recv(&self) -> Result<T, TryRecvError> {
        self.answer.try_recv()
    }
}

impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        self.called_off.store(true, Ordering::SeqCst);
    }
}

/// Run by the one who asks once a [`Pending`] has its answer, or will have none.
pub type Answered = Box<dyn FnOnce() + Send>;

/// How the `Fn` layer and the key map of a vendor's boards are read. It only asks: nothing on the board changes.
#[derive(Debug, Clone, Copy)]
pub struct FnInterface {
    pub hid: VendorHid,
    pub read: fn(&mut dyn HidPort) -> io::Result<FnLayer>,
    pub read_keys: fn(&mut dyn HidPort) -> io::Result<KeySetup>,
    /// Which profile is the active one: a number that is another for another profile.
    pub read_profile: fn(&mut dyn HidPort) -> io::Result<u32>,
}
