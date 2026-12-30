//! What the `Fn` layer of a keyboard holds, what its keys are set to and the profile it is on, for the ones that can
//! be asked.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
};

use serde::{Deserialize, Serialize};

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
    /// The switch to this profile of the keyboard, counted from 0 as [`KeySetup::profile`] counts them.
    Profile(u8),
    /// Something else, with a short, fixed name for it: nothing of what a key is bound to is kept as text.
    Named(&'static str),
}

/// The keys as the user has set them, by matrix cell. One that is bound to nothing of its own, which leaves it as it is
/// on the layer below, is left out.
pub type KeyMap = Vec<((u8, u8), KeyUse)>;

/// A profile of the keyboard, as its user saved it in the vendor's app: a change tried there and not saved is not in
/// it. Only what the board told: a fact that is `false` or `Off` is off, or was not told.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardProfile {
    /// The number that `FnInterface::read_profile` gives for it. Two profiles of a board may have one name.
    pub id: u32,
    /// Empty when there is nothing to call it by.
    pub name: String,
    pub rapid_trigger: RapidTrigger,
    /// Two keys at least are set to cancel each other out.
    pub socd: bool,
    /// Keys are mapped to a gamepad.
    pub gamepad: bool,
    /// The board reads its keys faster, and has less light for it.
    pub tachyon: bool,
    /// What the profile leaves of the light, of 255. `None`: not told.
    pub brightness: Option<u8>,
}

impl BoardProfile {
    /// The percent of the light that the profile leaves, when that is less than all of it; `None` also when the board
    /// does not tell. The board takes the rest from whatever a program sends, so no program can bring it back. Some
    /// light is never said as none (0), and less than all never as all (100).
    pub fn dimmed_to(&self) -> Option<u8> {
        let left = u32::from(self.brightness.filter(|&b| b < u8::MAX)?);
        let percent = (left * 100 + 127) / 255;
        Some(percent.clamp(u32::from(left > 0), 99) as u8)
    }
}

/// Which keys of a profile have rapid trigger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RapidTrigger {
    #[default]
    Off,
    /// Off, but for keys that have it on their own.
    SomeKeys,
    /// The profile has it on.
    On,
}

/// What a board tells of the profile it is on. The keys and the rest of the profile are read each on its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySetup {
    /// The active profile, as `FnInterface::read_profile` gives it.
    pub profile: u32,
    /// What the keys do, without `Fn` and while it is held; one that is not in the second map does what it does
    /// without. `None`: that could not be read.
    pub keys: Option<(KeyMap, KeyMap)>,
    /// `None`: that could not be read.
    pub details: Option<BoardProfile>,
    /// A part failed this time, as opposed to one the board does not have: another try may get it.
    pub missed: bool,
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

/// How the `Fn` layer, the key map and the profile of a vendor's boards are read. It only asks: nothing on the board
/// changes.
#[derive(Debug, Clone, Copy)]
pub struct FnInterface {
    pub hid: VendorHid,
    pub read: fn(&mut dyn HidPort) -> io::Result<FnLayer>,
    pub read_keys: fn(&mut dyn HidPort) -> io::Result<KeySetup>,
    /// The maps of [`Self::read_keys`] alone, with no [`KeySetup::details`]: fewer questions.
    pub read_maps: fn(&mut dyn HidPort) -> io::Result<KeySetup>,
    /// Which profile is the active one: a number that is another for another profile.
    pub read_profile: fn(&mut dyn HidPort) -> io::Result<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_profile_leaves_of_the_light_is_never_rounded_to_all_or_to_none() {
        for (brightness, left) in [
            (None, None),
            (Some(255), None),
            (Some(254), Some(99)),
            (Some(179), Some(70)),
            (Some(128), Some(50)),
            (Some(1), Some(1)),
            (Some(0), Some(0)),
        ] {
            let profile = BoardProfile {
                brightness,
                ..BoardProfile::default()
            };
            assert_eq!(profile.dimmed_to(), left, "{brightness:?}");
        }
    }
}
