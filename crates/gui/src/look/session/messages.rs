//! What goes out of a [`Session`](super::Session): requests with their tags, and things to say.

use led_core::{Profile, ProfileId, ipc::Request};

/// Comes back with the reply of a request: `Session::reply(tag, response)`.
#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Subscribe,
    /// `refresh`: every profile is read again, not only the new ones.
    List {
        epoch: u64,
        refresh: bool,
    },
    Get(ProfileId),
    Use {
        epoch: u64,
    },
    /// A preview of this look.
    Preview(ProfileId),
    /// The list asked for after the preview of `id` was refused, to tell whether that is news.
    Refused {
        id: ProfileId,
        why: String,
    },
    Revert,
    /// A profile being made, by its number.
    Make(u64),
    SaveCheck(ProfileId),
    Save(Box<Profile>),
    SweepCheck(ProfileId),
    Sweep(ProfileId),
    Delete(ProfileId),
    Rename(ProfileId, String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// Send in this order, on the one connection.
    Send(Request, Tag),
    Notice(Notice),
    /// Something the screens show is different: read it again.
    Changed,
}

/// Toasts and errors. The words are the screen's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// A preset in use is in My looks now. With `undo`, the toast calls `undo_keep`.
    Kept { name: String, undo: bool },
    /// The toast calls `restore_changes`.
    ChangesUndone { name: String },
    /// The toast calls `undo_delete`.
    Deleted { name: String },
    /// A look with unsaved changes was saved somewhere else; Save will make a new look.
    ChangedElsewhere { name: String },
    /// A look with unsaved changes was deleted somewhere else; they are the look `name` now.
    DeletedElsewhere { name: String },
    /// Save made the new look `name` and left the newer saved one alone.
    SavedAsNew { name: String },
    /// Changes to a preset that was still being made at the last close are the look `name` now.
    Recovered { name: String },
    /// What was asked for with `say_when_on_keyboard` is on the keyboard. With `undo`, the toast calls `undo_use`.
    OnKeyboard { name: String, undo: bool },
    /// The changes are only in memory. Stays until the next good write.
    DraftNotWritten { name: String, why: String },
    /// Every draft is on disk again.
    DraftsWritten,
    /// Draft files that were damaged.
    DraftUnreadable { files: Vec<String> },
    /// Nothing was done: the daemon is not there.
    NotConnected,
    /// The daemon refused, or a name is not usable.
    Failed(String),
}
