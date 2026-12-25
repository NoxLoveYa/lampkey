//! The lines above every screen (`notices` of the kit's window): Lampkey has to start again, an update of a driver
//! is out. The rows are changed where they are, so a button keeps the focus while its line says something new.

use std::rc::Rc;

use slint::{ComponentHandle, Model as _, ModelRc, SharedString, VecModel};

use crate::{Icons, MainWindow, Notice};

pub(crate) struct Notices(Rc<VecModel<Notice>>);

/// The whole window when the tray app speaks another protocol: the restart line and the buttons of the window. It
/// takes a window without an `App`, so nothing can be sent.
pub(crate) fn only_restart(window: &MainWindow, text: &str) {
    window.set_outdated(true);
    Notices::new(window).restart(window, text);
}

impl Notices {
    pub(crate) fn new(window: &MainWindow) -> Notices {
        let rows = Rc::new(VecModel::default());
        window.set_lines(ModelRc::from(rows.clone()));
        Notices(rows)
    }

    /// The first line, without a button: nothing here can restart the tray app.
    pub(crate) fn restart(&self, window: &MainWindow, text: &str) {
        self.0.insert(
            0,
            Notice {
                icon: window.global::<Icons<'_>>().get_alert(),
                text: text.into(),
                ..Notice::default()
            },
        );
    }

    /// The line of the driver update; an empty `text` takes it away.
    pub(crate) fn update(&self, window: &MainWindow, text: SharedString) {
        // Only this line has a second button.
        let at = self.0.iter().position(|notice| !notice.other.is_empty());
        if text.is_empty() {
            if let Some(at) = at {
                self.0.remove(at);
            }
            return;
        }
        let notice = Notice {
            icon: window.global::<Icons<'_>>().get_download(),
            text,
            action: "Update".into(),
            other: "Later".into(),
        };
        match at {
            // A row written again is drawn again, also when nothing in it changed.
            Some(at) if self.0.row_data(at).as_ref() == Some(&notice) => {}
            Some(at) => self.0.set_row_data(at, notice),
            None => self.0.push(notice),
        }
    }
}
