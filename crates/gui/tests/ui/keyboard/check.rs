//! The layout check: the lit key, the answers, the result, and "Choose myself".

use gui::{KeyboardCheck, KeyboardPage, Screen, app::Tag, client::Incoming, sample};
use led_core::{
    DeviceId, KeyId, LayoutVariant,
    device::LayoutCheckState,
    ipc::{Request, Response},
};
use slint::{ComponentHandle, Model as _, platform::Key};

use super::desk::{Desk, chosen_on_stage, he60_plus, he60_plus_iso, id, keyboard};
use crate::support::{click, daemon::Ctx, error, go, press_key, press_text, shell};

/// What was asked of the daemon besides the colours the keyboard shows.
fn taken(c: &Ctx) -> Vec<(Request, Tag)> {
    let mut sent = c.take();
    sent.retain(|(r, _)| {
        !matches!(
            r,
            Request::Subscribe(_) | Request::Unsubscribe(_) | Request::GetFrame { .. }
        )
    });
    sent
}

#[test]
fn the_check_from_start_to_the_layout() {
    let c = Ctx::on(Screen::Lighting);
    let (window, app) = (&c.window, &c.app);
    let ui = window.global::<gui::KeyboardUi>();
    go(window, Screen::Keyboard);
    c.pump();
    let d2 = DeviceId("d2".into());
    let row = ui
        .get_button_rows()
        .iter()
        .position(|r| r.text == "Wooting 80HE")
        .unwrap();
    ui.invoke_button_picked(row as i32);
    c.pump();
    assert!(ui.get_should_check(), "its layout is a guess");

    ui.invoke_check();
    let asked = taken(&c);
    assert_eq!(asked[0].0, Request::StartLayoutCheck { device: d2.clone() });
    assert_eq!(ui.get_page(), KeyboardPage::Check);
    assert_eq!(ui.get_check_phase(), KeyboardCheck::Starting);
    let step = |n: u8, key: KeyId| LayoutCheckState::Step {
        step: n,
        of: 3,
        key,
        layout_id: "sample-60-iso".into(),
    };
    app.handle(Incoming::Reply(
        Tag::CheckStart(d2.clone()),
        Response::LayoutCheck(step(1, KeyId::IntlBackslash)),
    ));
    let asked = taken(&c);
    assert_eq!(
        asked[0].0,
        Request::GetLayout {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    app.handle(Incoming::Reply(
        Tag::CheckLayout(d2.clone(), "sample-60-iso".into()),
        Response::Layout(sample::ansi_60(true)),
    ));
    assert_eq!(app.check_lit(), Some(KeyId::IntlBackslash));
    assert_eq!(chosen_on_stage(window).len(), 1, "one lit key on the stage");
    assert_eq!(ui.get_check_phase(), KeyboardCheck::Step);

    // The answer comes from the window's own key events (the text fallback here; winit reports the
    // physical key on a real window).
    press_text(window, "<");
    let asked = taken(&c);
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: Some(KeyId::IntlBackslash)
        }
    );
    // A second press before the reply is not a second answer.
    press_text(window, "<");
    assert!(c.take().is_empty());
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(step(2, KeyId::KeyZ)),
    ));
    assert_eq!(ui.get_check_step(), 2);
    ui.invoke_check_skip();
    let asked = taken(&c);
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: None
        }
    );
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(LayoutCheckState::Done {
            layout_id: "sample-60-iso".into(),
            name: "Sample 60% ISO".into(),
            variant: LayoutVariant::Iso,
        }),
    ));
    assert_eq!(ui.get_check_phase(), KeyboardCheck::Done);
    assert_eq!(ui.get_check_result(), "ISO");
    ui.invoke_check_use();
    let asked = taken(&c);
    assert!(
        matches!(asked[0].0, Request::CancelLayoutCheck { .. }),
        "{asked:?}"
    );
    assert_eq!(
        asked[1].0,
        Request::SetLayoutOverride {
            device: d2,
            layout_id: Some("sample-60-iso".into())
        }
    );
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
}

fn desk() -> Desk {
    let d = Desk::new(Some("1.8.0"));
    let layouts = [he60_plus(), he60_plus_iso()];
    d.plug(he60_plus(), vec![keyboard("d1", "Wooting 60HE+", &layouts)]);
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();
    d.asked();
    d
}

fn answered(key: Option<KeyId>) -> Request {
    Request::LayoutCheckAnswer {
        device: id("d1"),
        pressed: key,
    }
}

fn cancelled() -> Request {
    Request::CancelLayoutCheck { device: id("d1") }
}

/// The keys of the window are answers, but the buttons work with them too.
#[test]
fn keys_answer_and_still_reach_the_buttons() {
    let d = desk();
    let (ui, window) = (d.ui(), &d.c.window);
    ui.invoke_check();
    d.shots("kb-check-start");
    d.check_step("d1", 1, KeyId::Backslash, &he60_plus());
    d.asked();
    d.shots("kb-check");

    // Tab goes over the back button to "Skip this key"; Enter there skips and is no answer, by text or by its place on the keyboard.
    assert!(ui.get_check_listens());
    press_key(window, Key::Tab);
    press_key(window, Key::Tab);
    assert!(!ui.get_check_listens(), "a button has the focus");
    d.c.app.check_physical_key(Some(KeyId::Enter));
    assert!(d.asked().is_empty(), "Enter on a button is no answer");
    press_text(window, "\n");
    assert_eq!(d.asked(), [answered(None)]);
    d.check_step("d1", 2, KeyId::Enter, &he60_plus());
    assert!(ui.get_check_listens(), "the next key is an answer again");
    d.asked();
    d.c.app.check_physical_key(None);
    assert!(d.asked().is_empty(), "a key without a name is no answer");
    d.c.app.check_physical_key(Some(KeyId::Enter));
    assert_eq!(d.asked(), [answered(Some(KeyId::Enter))]);

    // Esc answers when it is the lit key, else it ends the check.
    d.check_step("d1", 3, KeyId::Escape, &he60_plus());
    d.asked();
    assert!(ui.get_check_asks_esc());
    press_key(window, Key::Escape);
    assert_eq!(d.asked(), [answered(Some(KeyId::Escape))]);
    assert_eq!(ui.get_page(), KeyboardPage::Check);
    // The answer is on its way: Esc is the way out now, whatever was lit.
    d.check_step("d1", 3, KeyId::KeyA, &he60_plus());
    d.asked();
    press_key(window, Key::Escape);
    assert_eq!(d.asked(), [cancelled()]);
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
}

#[test]
fn no_layout_fits_and_choosing_one() {
    let d = desk();
    let (ui, window) = (d.ui(), &d.c.window);
    ui.invoke_check();
    d.check_step("d1", 1, KeyId::Backslash, &he60_plus());
    d.check_says("d1", LayoutCheckState::Inconclusive);
    assert_eq!(ui.get_check_phase(), KeyboardCheck::Unsure);
    assert!(chosen_on_stage(window).is_empty(), "no key is lit");
    d.shots("kb-check-unsure");
    // "Try again" has the focus.
    d.asked();
    press_text(window, "\n");
    assert_eq!(
        d.asked(),
        [Request::StartLayoutCheck { device: id("d1") }],
        "the same check once more"
    );
    assert_eq!(ui.get_check_phase(), KeyboardCheck::Starting);
    d.check_step("d1", 1, KeyId::Backslash, &he60_plus());
    assert!(ui.get_check_listens(), "it listens again");
    d.asked();
    ui.invoke_check_layout_picked(3);
    assert_eq!(
        d.asked(),
        [
            cancelled(),
            Request::SetLayoutOverride {
                device: id("d1"),
                layout_id: Some(he60_plus_iso().id)
            }
        ]
    );
    assert_eq!(ui.get_page(), KeyboardPage::Setup);

    // The result.
    ui.invoke_check();
    d.check_step("d1", 3, KeyId::Backslash, &he60_plus());
    d.check_says(
        "d1",
        LayoutCheckState::Done {
            layout_id: he60_plus().id,
            name: "Wooting 60HE+ ANSI".into(),
            variant: LayoutVariant::Ansi,
        },
    );
    d.shots("kb-check-done");
    d.asked();
    press_text(window, "\n");
    assert_eq!(d.asked().len(), 2, "Enter uses the layout");

    // The daemon refuses the check: its words, and the setup.
    ui.invoke_check();
    d.asked();
    d.c.app.handle(Incoming::Reply(
        Tag::CheckStart(id("d1")),
        Response::Error("Finish the calibration first.".into()),
    ));
    assert!(error(window).contains("Finish the calibration first."));
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
    assert!(d.asked().is_empty(), "nothing started, nothing to end");
}

/// "Check it" on the strip over Lighting opens the check at once.
#[test]
fn the_check_starts_from_lighting() {
    let d = Desk::new(Some("1.8.0"));
    let mut board = keyboard("d1", "Wooting 60HE+", &[he60_plus(), he60_plus_iso()]);
    board.status = led_core::device::DeviceStatus::LayoutGuessed;
    board.layout.as_mut().unwrap().status = led_core::LayoutStatus::Guessed;
    d.plug(he60_plus(), vec![board]);
    let window = &d.c.window;
    assert_eq!(d.c.model().get_banner_action(), "Check it");
    d.asked();
    d.c.model().invoke_banner_clicked();
    assert_eq!(shell(window).get_screen(), Screen::Keyboard);
    assert_eq!(d.ui().get_page(), KeyboardPage::Check);
    assert_eq!(d.asked(), [Request::StartLayoutCheck { device: id("d1") }]);
    d.check_step("d1", 1, KeyId::KeyG, &he60_plus());
    d.asked();
    // A click on the stage answers nothing: only the real key does.
    click(window, d.key_at(&he60_plus(), KeyId::KeyG));
    assert!(d.asked().is_empty());
    press_text(window, "g");
    assert_eq!(d.asked(), [answered(Some(KeyId::KeyG))]);
}
