//! The draft of the look in use: every edit of any screen goes through here, so all screens hear of it and the keyboard
//! shows it.

use super::App;
use crate::draft::Draft;

impl App {
    /// Runs `f` on the draft; `None` while the active profile is not loaded yet.
    pub(crate) fn with_draft<R>(&self, f: impl FnOnce(&mut Draft) -> R) -> Option<R> {
        self.state.borrow_mut().draft.as_mut().map(f)
    }

    /// The draft changed: redraw the layer list and inspector, and send it to the daemon when Apply live is on.
    /// `write_sliders` is false while a slider of the inspector is being dragged, so it isn't moved under the pointer.
    pub(crate) fn edited(&self, write_sliders: bool) {
        self.drop_edit_undo();
        self.state.borrow_mut().paint_gen += 1;
        self.draft_changed(write_sliders);
        self.schedule_preview();
    }

    /// Tells the areas that the draft, or the selected layer, is another one. An edit calls [`App::edited`] instead.
    pub(crate) fn draft_changed(&self, write_sliders: bool) {
        self.tell(|area| area.draft_changed(self, write_sliders));
    }

    /// Runs `edit` on the selected layer and sends the change.
    pub(crate) fn edit_selected(
        &self,
        write_sliders: bool,
        edit: impl FnOnce(&mut led_core::Layer),
    ) {
        let done = self
            .with_draft(|d| match d.selected() {
                Some(i) => d.edit_layer(i, edit),
                None => false,
            })
            .unwrap_or(false);
        if done {
            self.edited(write_sliders);
        }
    }

    /// For tests: the draft as the daemon would be sent it.
    #[doc(hidden)]
    pub fn draft_profile(&self) -> Option<led_core::Profile> {
        self.state
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.profile().clone())
    }
}
