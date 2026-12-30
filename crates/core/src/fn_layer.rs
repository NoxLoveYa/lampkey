//! What the `Fn` layer of a keyboard holds, for the ones that can be asked.

use std::io;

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

/// A HID interface of a vendor that answers questions.
pub trait HidPort {
    /// Sends `question` as a feature report (the report id in front) and gives the first input report, as `ReadFile`
    /// returns it, that `is_answer` takes. Other programs' answers arrive too: `is_answer` must tell them apart.
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>>;
}

/// How the `Fn` layer of a vendor's boards is read. It only asks: nothing on the board changes.
#[derive(Debug, Clone, Copy)]
pub struct FnInterface {
    /// Usage page of the interface's top-level collection.
    pub usage_page: u16,
    pub read: fn(&mut dyn HidPort) -> io::Result<FnLayer>,
}
