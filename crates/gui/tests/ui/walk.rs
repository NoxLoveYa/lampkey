//! The app by keys alone: what has the focus can always be seen, and it is never lost.

use gui::{FocusMode, KeyboardPage, KeyboardUi, Screen};
use led_core::ipc::Request;
use slint::platform::Key::{
    self, Backtab as Back, DownArrow as Down, Escape, LeftArrow as Left, Return as Enter,
    RightArrow as Right, Tab,
};
use slint::{ComponentHandle, SharedPixelBuffer};

use crate::{
    keyboard::desk::{Desk, he60_plus, he60_plus_iso, keyboard, lekker, with_switch},
    support::{daemon::Ctx, press_key, press_text, render, resize, settle, shell},
};

/// Presses keys and looks for the focus after each.
struct Walk<'a> {
    c: &'a Ctx,
}

impl<'a> Walk<'a> {
    /// With reduced motion, so that two pictures differ only where something happened.
    fn new(c: &'a Ctx) -> Self {
        c.host.reduced_motion.set(true);
        c.app.refresh_reduced_motion();
        c.pump();
        Self { c }
    }

    /// Presses `keys`; `screen` is on show then. Returns what the app asked the daemon.
    fn press(&self, keys: &[Key], screen: Screen) -> Vec<Request> {
        let mut log = Vec::new();
        for (i, &k) in keys.iter().enumerate() {
            let before = shell(&self.c.window).get_screen();
            press_key(&self.c.window, k);
            log.extend(self.c.pump());
            settle();
            // A field that went with its screen must not leave `typing` behind: every check below would pass.
            assert!(
                before == shell(&self.c.window).get_screen()
                    || !self.c.window.global::<FocusMode>().get_typing(),
                "still typing after key {i} on the way to {screen:?}"
            );
            assert!(
                self.focus_shows(),
                "no focus on {:?} after key {i} on the way to {screen:?}",
                shell(&self.c.window).get_screen()
            );
        }
        assert_eq!(shell(&self.c.window).get_screen(), screen);
        log
    }

    /// Whether the picture has something that is only there while the keys move the focus. A text field shows its
    /// caret and its ring in any case.
    fn focus_shows(&self) -> bool {
        let mode = self.c.window.global::<FocusMode>();
        if mode.get_typing() {
            return true;
        }
        let picture = |keys: bool| -> SharedPixelBuffer<_> {
            mode.set_keyboard(keys);
            settle();
            render()
        };
        assert!(mode.get_keyboard(), "a key moved the focus last");
        let without = picture(false);
        picture(true).as_bytes() != without.as_bytes()
    }
}

#[test]
fn a_look_is_changed_and_saved_with_the_keys() {
    let c = Ctx::on(Screen::Lighting);
    let w = Walk::new(&c);
    // The strip: Night, and back to Gaming.
    w.press(&[Right, Enter, Left, Enter], Screen::Lighting);
    w.press(&[Back, Enter], Screen::Customise);
    // The second colour: its editor, the button for one more, the field of colours.
    let before = c.draft();
    w.press(&[Right, Enter, Tab, Tab, Left], Screen::Customise);
    assert!(c.draft() != before, "the arrow changed the colour");
    // Esc closes the editor only.
    w.press(&[Escape], Screen::Customise);
    w.press(&[Back, Enter], Screen::Layers);
    // "Add", then back out step by step.
    w.press(&[Back, Enter], Screen::Picker);
    w.press(&[Escape], Screen::Layers);
    w.press(&[Escape], Screen::Customise);
    // Layers, the effect, Done, Save. "Save" goes when it is done and leaves the focus to "Done".
    let log = w.press(&[Back, Back, Back, Back, Enter], Screen::Customise);
    let saves = |r: &Request| matches!(r, Request::SaveProfile(_));
    assert!(log.iter().any(saves), "{log:?}");
    w.press(&[Enter], Screen::Lighting);
}

#[test]
fn a_preset_is_kept_and_used_with_the_keys() {
    let c = Ctx::on(Screen::Lighting);
    let w = Walk::new(&c);
    // The end of the strip, then the bar.
    w.press(&[Tab, Tab, Tab, Enter], Screen::Presets);
    w.press(&[Enter], Screen::Preset);
    // "Save to My looks" goes when it is done and leaves the focus to "Use".
    let looks = c.fake.borrow().list().profiles.len();
    w.press(&[Back, Enter], Screen::Preset);
    assert_eq!(c.fake.borrow().list().profiles.len(), looks + 1);
    let log = w.press(&[Enter], Screen::Preset);
    assert!(!log.is_empty(), "Use");
    w.press(&[Escape], Screen::Presets);
}

#[test]
fn a_keyboard_is_set_up_with_the_keys() {
    let d = Desk::new(Some("1.8.0"));
    let entry = keyboard("d1", "Wooting 60HE+", &[he60_plus(), he60_plus_iso()]);
    d.plug(he60_plus(), vec![with_switch(entry, lekker())]);
    let page = || d.c.window.global::<KeyboardUi>().get_page();
    let w = Walk::new(&d.c);
    // The strip is scrolled to its end, so the chosen card is out of view when Lighting comes back.
    w.press(&[Tab, Enter, Enter], Screen::Lighting);
    // The keyboard in the bar opens a menu.
    w.press(&[Tab, Tab, Tab, Tab, Enter, Down, Enter], Screen::Keyboard);
    w.press(&[Tab, Tab, Tab, Enter], Screen::Keyboard);
    assert_eq!(page(), KeyboardPage::Calibrate);
    // A block, the next round, and "Back a round", which goes with the round.
    w.press(&[Right, Enter, Back, Enter], Screen::Keyboard);
    assert_eq!(page(), KeyboardPage::Calibrate);
    w.press(&[Escape], Screen::Keyboard);
    assert_eq!(page(), KeyboardPage::Setup);
    w.press(&[Escape], Screen::Lighting);
}

#[test]
fn a_look_is_renamed_and_brought_back_with_the_keys() {
    let c = Ctx::on(Screen::Lighting);
    let w = Walk::new(&c);
    w.press(&[Tab, Tab, Tab, Tab, Enter], Screen::Looks);
    // The second card, its button, its menu; the first row is "Rename". The name is selected, so typing replaces it.
    w.press(&[Right, Tab, Tab, Enter, Enter], Screen::Looks);
    press_text(&c.window, "Bed");
    let log = w.press(&[Enter], Screen::Looks);
    let renames = |r: &Request| matches!(r, Request::RenameProfile { name, .. } if name == "Bed");
    assert!(log.iter().any(renames), "{log:?}");
    // The focus is back on the menu. Cancel leaves the look as it is.
    w.press(&[Enter, Enter, Escape], Screen::Looks);
    w.press(&[Enter, Key::End, Enter, Back, Enter], Screen::Looks);
    let looks = || c.fake.borrow().list().profiles.len();
    let before = looks();
    w.press(&[Enter, Key::End, Enter], Screen::Looks);
    press_key(&c.window, Enter);
    c.pump();
    assert_eq!(looks(), before - 1);
    // From the card over its two buttons to "Undo" of the message, which goes when it is done. `Walk::press` takes its
    // time after each key, and the message does not wait that long.
    for _ in 0..3 {
        press_key(&c.window, Tab);
    }
    settle();
    w.press(&[Enter], Screen::Looks);
    assert_eq!(looks(), before);
    w.press(&[Tab], Screen::Looks);
}

#[test]
fn the_licences_are_read_with_the_keys() {
    let c = Ctx::on(Screen::Lighting);
    let w = Walk::new(&c);
    // The strip, its end, the three areas, the keyboard and the gear.
    w.press(&[Tab, Tab, Tab, Tab, Tab, Tab, Enter], Screen::Settings);
    w.press(&[Right, Enter], Screen::About);
    w.press(&[Tab, Enter], Screen::Licences);
    w.press(&[Key::PageDown, Down, Key::Home, Escape], Screen::About);
    w.press(&[Tab], Screen::About);
}

#[test]
fn a_look_is_deleted_with_the_keys() {
    let c = Ctx::on(Screen::Lighting);
    let w = Walk::new(&c);
    w.press(&[Tab, Tab, Tab, Tab, Enter], Screen::Looks);
    // The second card, its button, its menu; the last row is "Delete", and the dialog asks.
    let log = w.press(
        &[Right, Tab, Tab, Enter, Key::End, Enter, Enter],
        Screen::Looks,
    );
    let deletes = |r: &Request| matches!(r, Request::DeleteProfile { .. });
    assert!(log.iter().any(deletes), "{log:?}");
    // The focus went to a card that is there: the keys go on.
    w.press(&[Left, Enter], Screen::Lighting);
}

#[test]
fn tab_brings_every_setting_into_view() {
    let c = Ctx::on(Screen::Settings);
    resize(900, 600);
    let w = Walk::new(&c);
    let mode = c.window.global::<FocusMode>();
    let mut lowest: f32 = 0.0;
    for _ in 0..30 {
        w.press(&[Tab], Screen::Settings);
        let end = mode.get_focused_y() + mode.get_focused_height();
        lowest = lowest.max(end);
        // The control with the focus was told where it was before the page moved, so ask again.
        press_key(&c.window, Key::Shift);
        let end = mode.get_focused_y() + mode.get_focused_height();
        assert!(end <= 600.0 && mode.get_focused_y() >= 0.0, "{end}");
    }
    assert!(
        lowest > 600.0,
        "the page is longer than the window: {lowest}"
    );
}
