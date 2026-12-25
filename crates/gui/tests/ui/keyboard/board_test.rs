//! The keyboard test: when it opens, what each answer tells the daemon, the walk over the keys, and the report.

use std::cell::Cell;

use gui::{KeyboardPage, KeyboardTest, LightingUi, Screen, app::Tag, client::Incoming, sample};
use led_core::{
    KeyId, Rgb,
    board_test::{
        BoardTestState, KeyAsk, TestAnswer, TestOutcome, TestReport, TestStatus, TestStep,
    },
    device::{DeviceEntry, DeviceStatus, Event},
    ipc::{Request, Response},
};
use slint::{ComponentHandle as _, Model as _, platform::Key};

use super::desk::{Desk, chosen_on_stage, id, keyboard};
use crate::support::{error, go, nav, press_key, press_text, settle, shell};

const RED: Rgb = Rgb::new(255, 0, 0);

fn board(test: TestStatus) -> DeviceEntry {
    DeviceEntry {
        provider: "qwertykey".into(),
        test: Some(test),
        ..keyboard("q", "QK61 HE Phantom", &[sample::ansi_61()])
    }
}

/// The window with one such board, and what the daemon says about its test.
struct Bench {
    d: Desk,
    seq: Cell<u32>,
}

impl Bench {
    fn new(test: TestStatus) -> Self {
        let d = Desk::new(None);
        d.plug(sample::ansi_61(), vec![board(test)]);
        Self {
            d,
            seq: Cell::new(1),
        }
    }

    /// The introduction was read and "Start the test" pressed.
    fn begun() -> Self {
        let b = Self::new(TestStatus::New);
        press_key(&b.d.c.window, Key::Return);
        assert_eq!(b.answers(), [TestAnswer::Yes], "the button has the focus");
        b
    }

    fn page(&self) -> Option<KeyboardPage> {
        (nav(&self.d.c.window).get_screen() == Screen::Keyboard).then(|| self.d.ui().get_page())
    }

    fn state(&self, step: TestStep) -> BoardTestState {
        self.seq.set(self.seq.get() + 1);
        let step_no = match &step {
            TestStep::Intro => 1,
            TestStep::Reading => 2,
            TestStep::Solid { .. } => 3,
            TestStep::Key { .. } => 4,
            TestStep::Moving => 5,
            TestStep::Typing => 6,
            TestStep::Holding { .. } => 7,
            TestStep::Steady { .. } => 8,
            TestStep::Replug { .. } => 9,
            TestStep::Restored => 10,
        };
        BoardTestState::Step {
            step,
            step_no,
            steps: 10,
            seq: self.seq.get(),
        }
    }

    /// The daemon answers the last answer with `step`.
    fn replies(&self, step: TestStep) {
        let state = self.state(step);
        self.reply(Response::BoardTest(state));
    }

    fn reply(&self, response: Response) {
        let tag = Tag::TestAnswer(id("q"));
        self.d.c.app.handle(Incoming::Reply(tag, response));
        settle();
    }

    fn event(&self, state: BoardTestState) {
        self.d.c.app.handle(Incoming::Event(Event::BoardTest {
            device: id("q"),
            state,
        }));
        settle();
    }

    fn answers(&self) -> Vec<TestAnswer> {
        let asked = self.d.asked().into_iter();
        asked
            .filter_map(|r| match r {
                Request::BoardTestAnswer { answer, .. } => Some(answer),
                _ => None,
            })
            .collect()
    }

    fn done(&self, report: TestReport) {
        self.reply(Response::BoardTest(BoardTestState::Done(Box::new(report))));
    }
}

fn key(key: KeyId, n: u16, ask: KeyAsk) -> TestStep {
    TestStep::Key {
        key,
        n,
        of: 61,
        ask,
    }
}

fn report(outcome: TestOutcome, findings: &[&str]) -> TestReport {
    let mut text = String::from(
        "led-setter keyboard test\nKeyboard: QK61 HE Phantom\nFirmware: 3.22\nled-setter: 1.1.0\n\
         Windows: 11 (26300)\n\nResult: works, 2 keys differ\n\nRed: all keys\nGreen: all keys\nBlue: all keys\n",
    );
    for n in 1..=61 {
        text.push_str(&format!("Key {n}: as lit\n"));
    }
    TestReport {
        outcome,
        summary: "QK61 HE Phantom, firmware 3.22: works, 2 keys differ".into(),
        findings: findings.iter().map(|&f| f.to_owned()).collect(),
        text,
        file: Some(r"C:\Users\Someone\AppData\led-setter\logs\keyboard-test.txt".into()),
    }
}

const FINDINGS: [&str; 2] = [
    "The key Right Alt did not light up.",
    "The menu key lit up when Fn should have.",
];

#[test]
fn it_opens_by_itself_for_a_new_board_only() {
    for status in [TestStatus::Later, TestStatus::Failed, TestStatus::Passed] {
        let b = Bench::new(status);
        assert_eq!(b.page(), None, "{status:?}");
        // One that did not pass is not lit, and Lighting says so with the way to the test.
        let lighting = b.d.c.window.global::<LightingUi<'_>>();
        let button = match status {
            TestStatus::Later => "Test it",
            TestStatus::Failed => "Test again",
            _ => "",
        };
        assert_eq!(lighting.get_sub_action(), button);
        assert_eq!(lighting.get_trouble(), !button.is_empty());
        if !button.is_empty() {
            lighting.invoke_sub_action_clicked();
            assert_eq!(b.page(), Some(KeyboardPage::Test));
        }
    }

    // "Not now" leads back, and the daemon keeps it for later.
    let b = Bench::new(TestStatus::New);
    let ui = b.d.ui();
    assert_eq!(b.page(), Some(KeyboardPage::Test));
    assert_eq!(ui.get_test_phase(), KeyboardTest::Intro);
    ui.invoke_test_not_now();
    assert_eq!(nav(&b.d.c.window).get_screen(), Screen::Lighting);
    assert_eq!(b.d.asked(), [Request::PutOffBoardTest { device: id("q") }]);
    // It is still new for the list until the daemon says so: it does not open twice.
    b.d.change(board(TestStatus::New));
    assert_eq!(b.page(), None);
    // The setup has the way to it.
    b.d.change(board(TestStatus::Later));
    go(&b.d.c.window, Screen::Keyboard);
    b.d.c.pump();
    assert_eq!(ui.get_state_action(), "Test it");
    ui.invoke_state_clicked();
    assert_eq!(ui.get_page(), KeyboardPage::Test);
}

#[test]
fn someone_who_is_busy_is_asked_first() {
    let d = Desk::new(None);
    go(&d.c.window, Screen::Settings);
    d.plug(sample::ansi_61(), vec![board(TestStatus::New)]);
    assert_eq!(nav(&d.c.window).get_screen(), Screen::Settings);
    let shell = shell(&d.c.window);
    assert!(shell.get_toast_open());
    assert!(
        shell.get_toast_text().starts_with("QK61 HE Phantom is new"),
        "{}",
        shell.get_toast_text()
    );
}

#[test]
fn every_button_is_the_answer_it_says() {
    use TestAnswer::{Nothing, Other, Some, Yes};
    let b = Bench::begun();
    let ui = b.d.ui();
    b.replies(TestStep::Reading);
    assert_eq!(ui.get_test_phase(), KeyboardTest::Wait);

    let color = RED;
    let look = key(KeyId::MetaLeft, 56, KeyAsk::Look);
    let steps: [(TestStep, &[(&str, TestAnswer)]); 7] = [
        (
            TestStep::Solid { color },
            &[
                ("All keys are red", Yes),
                ("Only some keys", Some),
                ("Another colour", Other),
                ("No light", Nothing),
            ],
        ),
        (
            key(KeyId::KeyA, 30, KeyAsk::Press),
            &[("No key is lit", Nothing)],
        ),
        (
            look,
            &[
                ("This key is lit", Yes),
                ("Another key is lit", Other),
                ("No key is lit", Nothing),
            ],
        ),
        (
            TestStep::Moving,
            &[
                ("They move smoothly", Yes),
                ("They jerk or flicker", Some),
                ("No light", Nothing),
            ],
        ),
        (
            TestStep::Typing,
            &[
                ("Every letter, once", Yes),
                ("Some are missing or double", Other),
            ],
        ),
        (
            TestStep::Steady { color },
            &[
                ("It stayed the same", Yes),
                ("It changed or went out", Other),
            ],
        ),
        (
            TestStep::Restored,
            &[
                ("It looks as before", Yes),
                ("It looks different", Other),
                ("No light", Nothing),
            ],
        ),
    ];
    for (step, want) in steps {
        for (i, (text, answer)) in want.iter().enumerate() {
            b.replies(step.clone());
            let shown = ui.get_test_answers();
            assert_eq!(shown.row_count(), want.len());
            assert_eq!(shown.row_data(i).unwrap(), *text);
            ui.invoke_test_answered(i as i32);
            // A second click before the reply is none.
            ui.invoke_test_answered(i as i32);
            assert_eq!(b.answers(), [*answer], "{text}");
        }
        // "Stop here" is on every page, and leads to the report.
        b.replies(step);
        ui.invoke_test_stop();
        assert_eq!(b.answers(), [TestAnswer::Stop]);
        b.reply(Response::Error("not now".into()));
        assert!(!error(&b.d.c.window).is_empty(), "a refusal is told");
        // Nobody is kept in a test that cannot end: start again.
        assert_eq!(nav(&b.d.c.window).get_screen(), Screen::Lighting);
        b.d.asked();
        b.d.c
            .window
            .global::<LightingUi<'_>>()
            .invoke_sub_action_clicked();
        b.d.c.pump();
        b.seq.set(1);
        ui.invoke_test_begin();
        assert_eq!(b.answers(), [TestAnswer::Yes]);
    }
}

#[test]
fn every_key_of_the_walk_is_an_answer() {
    let b = Bench::begun();
    let window = &b.d.c.window;
    b.replies(TestStep::Solid { color: RED });
    // Before the walk a key is a key: nothing is chosen by one still pressed.
    press_key(window, Key::Return);
    assert_eq!(b.answers(), []);
    b.d.ui().invoke_test_answered(0);
    b.answers();

    let keys = [
        (Key::Escape, KeyId::Escape),
        (Key::Tab, KeyId::Tab),
        (Key::Return, KeyId::Enter),
        (Key::Space, KeyId::Space),
        (Key::LeftArrow, KeyId::ArrowLeft),
        (Key::Backspace, KeyId::Backspace),
    ];
    for (n, (pressed, answer)) in (1..).zip(keys) {
        b.replies(key(answer, n, KeyAsk::Press));
        press_key(window, pressed);
        assert_eq!(b.answers(), [TestAnswer::Pressed(answer)]);
        assert_eq!(b.page(), Some(KeyboardPage::Test));
    }
    // Another key than the lit one is an answer too, and so is the next after a click on a button.
    b.replies(key(KeyId::KeyA, 30, KeyAsk::Press));
    // The picture must not tell which one it is.
    assert!(chosen_on_stage(window).is_empty());
    press_text(window, "s");
    assert_eq!(b.answers(), [TestAnswer::Pressed(KeyId::KeyS)]);
    b.replies(key(KeyId::KeyD, 32, KeyAsk::Press));
    b.d.ui().invoke_test_answered(0);
    assert_eq!(b.answers(), [TestAnswer::Nothing]);
    b.replies(key(KeyId::KeyF, 33, KeyAsk::Press));
    press_key(window, Key::Return);
    assert_eq!(b.answers(), [TestAnswer::Pressed(KeyId::Enter)]);
    // A key that is only looked at listens to none.
    b.replies(key(KeyId::MetaLeft, 56, KeyAsk::Look));
    press_text(window, "s");
    press_key(window, Key::Escape);
    assert_eq!(b.answers(), []);
    assert_eq!(b.page(), Some(KeyboardPage::Test));
}

#[test]
fn unplugging_it_keeps_the_test_open() {
    let b = Bench::begun();
    let ui = b.d.ui();
    b.replies(TestStep::Replug { unplugged: false });
    assert_eq!(ui.get_test_title(), "Unplug the keyboard");

    let mut gone = board(TestStatus::New);
    gone.status = DeviceStatus::Disconnected;
    b.d.change(gone);
    b.d.c
        .app
        .handle(Incoming::Event(Event::DeviceRemoved(id("q"))));
    b.d.c.pump();
    assert_eq!(b.page(), Some(KeyboardPage::Test));
    b.event(b.state(TestStep::Replug { unplugged: true }));
    assert_eq!(ui.get_test_title(), "Now plug it back in");

    b.d.change(board(TestStatus::New));
    assert_eq!(ui.get_test_title(), "Now plug it back in", "no new start");
    b.event(b.state(TestStep::Restored));
    ui.invoke_test_answered(0);
    assert_eq!(b.answers(), [TestAnswer::Yes]);
    assert!(error(&b.d.c.window).is_empty());
}

#[test]
fn a_step_that_was_overtaken_is_dropped() {
    let b = Bench::begun();
    let late = b.state(TestStep::Reading);
    b.replies(TestStep::Solid { color: RED });
    b.event(late);
    assert_eq!(b.d.ui().get_test_title(), "Are all keys red?");
}

#[test]
fn the_report_is_easy_to_send() {
    let b = Bench::begun();
    let ui = b.d.ui();
    let window = &b.d.c.window;
    b.replies(TestStep::Restored);
    let report = report(TestOutcome::Partly, &FINDINGS);
    b.done(report.clone());
    assert_eq!(b.page(), Some(KeyboardPage::Report));

    // Another program has the clipboard: it says so, and never that it is copied.
    let host = &b.d.c.host;
    host.clipboard_busy.set(true);
    ui.invoke_report_copy();
    assert!(!ui.get_report_copied() && !error(window).is_empty());
    host.clipboard_busy.set(false);
    // The button has the focus.
    press_key(window, Key::Return);
    assert_eq!(host.copied.borrow().as_deref(), Some(report.text.as_str()));
    assert!(ui.get_report_copied() && error(window).is_empty());

    ui.invoke_report_show_file();
    let file = report.file.clone().unwrap();
    assert_eq!(*host.files_shown.borrow(), [std::path::PathBuf::from(file)]);

    ui.invoke_report_on_github();
    let link = host.links.borrow().last().unwrap().clone();
    let query = link
        .strip_prefix("https://github.com/NoxLoveYa/led-setter/issues/new?title=")
        .unwrap();
    assert!(link.len() < 8_000);
    let plain = |c: char| c.is_ascii_alphanumeric() || "-._~%&=".contains(c);
    assert!(query.chars().all(plain), "{query}");
    assert!(query.contains("Right%20Alt%20did%20not%20light%20up"));
    assert!(!query.contains("as%20lit") && !query.contains("Someone"));

    // The board passed: on to its looks, lit like any other without a restart.
    b.d.change(board(TestStatus::Passed));
    ui.invoke_report_leave();
    b.d.c.pump();
    assert_eq!(nav(window).get_screen(), Screen::Lighting);
    assert!(!window.global::<LightingUi<'_>>().get_trouble());
}

/// Every page, for the eye: `target-shots/kb-test-*.png`.
#[test]
fn pages_of_the_test() {
    let b = Bench::new(TestStatus::New);
    b.d.shots("kb-test-01-intro");
    b.d.ui().invoke_test_begin();
    let blue = Rgb::new(0, 0, 255);
    let steps = [
        ("02-reading", TestStep::Reading),
        ("03-red", TestStep::Solid { color: RED }),
        ("04-key", key(KeyId::KeyG, 34, KeyAsk::Press)),
        ("04-key-first", key(KeyId::Escape, 1, KeyAsk::Press)),
        ("05-look", key(KeyId::MetaLeft, 56, KeyAsk::Look)),
        ("06-moving", TestStep::Moving),
        ("07-typing", TestStep::Typing),
        (
            "08-holding",
            TestStep::Holding {
                color: blue,
                seconds: 20,
            },
        ),
        ("09-steady", TestStep::Steady { color: blue }),
        ("10-unplug", TestStep::Replug { unplugged: false }),
        ("11-plug", TestStep::Replug { unplugged: true }),
        ("12-restored", TestStep::Restored),
    ];
    for (name, step) in steps {
        b.replies(step);
        if name == "06-moving" {
            press_text(&b.d.c.window, "The quick brown fox");
        }
        b.d.shots(&format!("kb-test-{name}"));
    }
    b.done(report(TestOutcome::Partly, &FINDINGS));
    b.d.shots("kb-test-13-report");
    b.d.ui().invoke_report_copy();
    b.d.shots("kb-test-14-copied");

    let b = Bench::begun();
    let mut none = report(TestOutcome::NoLight, &["No key lit up at all."]);
    none.file = None;
    b.done(none);
    b.d.shots("kb-test-15-no-light");
    let b = Bench::begun();
    b.done(report(TestOutcome::Works, &[]));
    b.d.shots("kb-test-16-works");

    let b = Bench::new(TestStatus::Later);
    b.d.shots("kb-test-17-lighting-not-lit");
    go(&b.d.c.window, Screen::Keyboard);
    b.d.c.pump();
    b.d.shots("kb-test-18-setup-later");
    b.d.change(board(TestStatus::Passed));
    b.d.shots("kb-test-19-setup-passed");
}
