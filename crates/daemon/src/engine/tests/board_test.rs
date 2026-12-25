//! The keyboard test against the real QwertyKey provider and its stand-in keyboard: everything above the HID layer.

use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use led_core::{
    DeviceId, KeyId, Rgb,
    board_test::{
        BoardTestState, KeyAsk, TestAnswer, TestOutcome, TestReport, TestStatus, TestStep,
    },
    device::{DeviceEntry, Event},
    ipc::{Request, Response},
    provider::ProviderFactory,
};
use platform::system_events::{UsbEvent, UsbId};
use provider_qwertykey::fake::FakeKeyboard;

use super::DEFAULT_COLOR;
use crate::{
    client::Client,
    engine::{self, EngineConfig, EngineHandle, Retry, fake::NoHost},
};

const SHOWN_AT_START: u8 = 5;

fn id() -> DeviceId {
    DeviceId("qwertykey:qk61he:0".into())
}

fn start_engine(keyboard: &FakeKeyboard, dir: &Path) -> EngineHandle {
    let factories: &'static [&'static dyn ProviderFactory] =
        Box::leak(Box::new([keyboard.factory()]));
    EngineHandle::spawn(EngineConfig {
        factories,
        devices_file: Some(dir.join("devices.json")),
        profiles_dir: Some(dir.join("profiles")),
        settings_file: Some(dir.join("settings.json")),
        providers_dir: None,
        catalog: catalog::embedded().clone(),
        retry: Retry {
            delay: Duration::from_millis(2),
            max: 20,
        },
        calibration_idle: engine::CALIBRATION_IDLE,
        logs_dir: Some(dir.join("logs")),
        test_hold: Duration::ZERO,
        held_check: engine::HELD_CHECK,
        renderer: engine::test_renderer::renderer,
        host: Arc::new(NoHost),
    })
    .unwrap()
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::yield_now();
    }
}

struct Rig {
    engine: EngineHandle,
    keyboard: FakeKeyboard,
    client: Client,
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let keyboard = FakeKeyboard::default();
        let dir = tempfile::tempdir().unwrap();
        let rig = Self {
            engine: start_engine(&keyboard, dir.path()),
            keyboard,
            client: Client::new(),
            dir,
        };
        wait_until("the keyboard", || rig.listed().is_some());
        rig
    }

    fn req(&self, request: Request) -> Response {
        self.engine.request(&self.client, request)
    }

    fn listed(&self) -> Option<DeviceEntry> {
        match self.req(Request::ListDevices) {
            Response::Devices(list) => list.into_iter().find(|d| d.id == id()),
            other => panic!("expected Devices, got {other:?}"),
        }
    }

    fn status(&self) -> Option<TestStatus> {
        self.listed().expect("listed").test
    }

    fn start(&self) -> Response {
        self.req(Request::StartBoardTest { device: id() })
    }

    fn answer(&self, answer: TestAnswer) -> BoardTestState {
        match self.req(Request::BoardTestAnswer {
            device: id(),
            answer,
        }) {
            Response::BoardTest(state) => state,
            other => panic!("expected BoardTest, got {other:?}"),
        }
    }

    fn step(&self, answer: TestAnswer) -> TestStep {
        step_of(self.answer(answer))
    }

    /// The state that comes by itself.
    fn event(&self) -> BoardTestState {
        let mut found = None;
        wait_until("a step of the test", || {
            while let Some(message) = self.client.outbox.try_next() {
                if let Response::Event(Event::BoardTest { state, .. }) = message {
                    found = Some(state);
                }
            }
            found.is_some()
        });
        found.unwrap()
    }

    fn plug(&self, plugged: bool) {
        self.keyboard.set_plugged(plugged);
        let usb = UsbId {
            vid: 0x2E3C,
            pid: 0xC365,
        };
        let event = if plugged {
            UsbEvent::Arrived(usb)
        } else {
            UsbEvent::Removed(usb)
        };
        self.engine.usb(event, Some(Vec::new()));
    }
}

fn step_of(state: BoardTestState) -> TestStep {
    match state {
        BoardTestState::Step { step, .. } => step,
        BoardTestState::Done(report) => panic!("the test ended: {}", report.text),
    }
}

fn done(state: BoardTestState) -> TestReport {
    match state {
        BoardTestState::Done(report) => *report,
        other => panic!("expected the report, got {other:?}"),
    }
}

/// Every key lit, and in one colour.
fn all(keyboard: &FakeKeyboard, colour: Rgb) -> bool {
    let lit = keyboard.lit();
    lit.len() == 61 && lit.iter().all(|(_, c)| *c == colour)
}

#[test]
fn nothing_is_lit_before_the_test_passed_and_the_way_that_worked_is_kept() {
    let r = Rig::new();
    assert_eq!(r.status(), Some(TestStatus::New));
    assert_eq!(r.keyboard.written().len(), 1, "only asked what it is");
    assert_eq!(
        r.req(Request::UnloadProvider {
            id: "qwertykey-hid".into()
        }),
        Response::Ok
    );
    assert!(r.listed().is_some(), "there is no library to unload");

    assert_eq!(
        r.start(),
        Response::BoardTest(BoardTestState::Step {
            step: TestStep::Intro,
            step_no: 1,
            steps: 12,
            seq: 1,
        })
    );
    assert_eq!(
        r.keyboard.written().len(),
        1,
        "the introduction sends nothing"
    );
    assert_eq!(r.step(TestAnswer::Yes), TestStep::Reading);
    let red = TestStep::Solid {
        color: Rgb::new(255, 0, 0),
    };
    assert_eq!(step_of(r.event()), red);
    assert!(all(&r.keyboard, Rgb::new(255, 0, 0)));

    let before = r.keyboard.written().len();
    assert_eq!(r.step(TestAnswer::Nothing), red, "the second way");
    let again = r.keyboard.written()[before..].to_vec();
    assert!(
        again.iter().any(|report| report[1..3] == [7, 0]),
        "which switches the mode by command 7"
    );

    r.step(TestAnswer::Yes);
    r.step(TestAnswer::Yes);
    let mut step = r.step(TestAnswer::Yes);
    while let TestStep::Key { key, ask, .. } = step {
        step = match ask {
            KeyAsk::Look => r.step(TestAnswer::Yes),
            KeyAsk::Press if key == KeyId::KeyA => {
                r.step(TestAnswer::Pressed(KeyId::KeyS));
                r.step(TestAnswer::Pressed(KeyId::KeyS))
            }
            KeyAsk::Press => r.step(TestAnswer::Pressed(key)),
        };
    }
    assert_eq!(step, TestStep::Moving);
    let still = r.keyboard.written().len();
    wait_until("the wave", || r.keyboard.written().len() > still + 24);
    r.step(TestAnswer::Yes);
    assert!(matches!(r.step(TestAnswer::Yes), TestStep::Holding { .. }));
    assert!(matches!(step_of(r.event()), TestStep::Steady { .. }));
    assert_eq!(
        r.step(TestAnswer::Yes),
        TestStep::Replug { unplugged: false }
    );
    assert_eq!(r.keyboard.mode(), SHOWN_AT_START, "given back first");
    r.plug(false);
    assert_eq!(step_of(r.event()), TestStep::Replug { unplugged: true });
    r.plug(true);
    assert_eq!(step_of(r.event()), TestStep::Restored);
    let report = done(r.answer(TestAnswer::Yes));

    assert_eq!(report.outcome, TestOutcome::Partly);
    assert_eq!(
        report.summary,
        "QK61 HE Phantom, firmware 3.22.04: works, 1 key differs"
    );
    let text = &report.text;
    assert!(text.contains("lit KeyA, pressed KeyS"), "{text}");
    assert!(text.contains("CK61USQMHMHEARGB"), "{text}");
    assert!(text.contains("2e3c:c365"), "{text}");
    // The second way's command 7 saved another selected set, which is noted and is no problem of its own.
    assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
    assert!(text.len() <= 20_000, "{}", text.len());
    // The keyboard's path, which the stand-in gives a serial number, and this user's folders.
    let folder = r.dir.path().display().to_string();
    for private in ["FAKE-SERIAL", "VID_2E3C", r"\\?\", folder.as_str()] {
        assert!(!text.contains(private), "{private} is in {text}");
    }
    let file = report.file.expect("written to the logs folder");
    assert!(
        file.ends_with("keyboard-test-qk61-he-phantom.txt"),
        "{file}"
    );
    assert_eq!(&fs::read_to_string(file).unwrap(), text);

    assert_eq!(r.status(), Some(TestStatus::Passed));
    assert!(all(&r.keyboard, DEFAULT_COLOR), "the profile shows now");

    // The next run of the daemon drives it, and by the way that worked.
    r.engine.shutdown();
    assert_eq!(r.keyboard.mode(), SHOWN_AT_START);
    let from = r.keyboard.written().len();
    let engine = start_engine(&r.keyboard, r.dir.path());
    wait_until("the profile", || all(&r.keyboard, DEFAULT_COLOR));
    assert!(
        r.keyboard.written()[from..]
            .iter()
            .any(|report| report[1..3] == [7, 0])
    );
    engine.shutdown();
}

/// The second way sends command 7, which the keyboard saves: unplugged then, it would start in our mode, dark.
#[test]
fn a_keyboard_unplugged_with_our_mode_saved_gets_its_lighting_back() {
    let r = Rig::new();
    r.start();
    r.step(TestAnswer::Yes);
    r.event();
    r.step(TestAnswer::Nothing);
    r.plug(false);
    assert_eq!(done(r.event()).outcome, TestOutcome::Stopped);
    r.plug(true);
    wait_until("its own lighting", || r.keyboard.mode() == SHOWN_AT_START);
}

#[test]
fn colours_that_reach_the_keyboards_memory_stop_the_test() {
    let r = Rig::new();
    r.keyboard.set_pages_reach_flash(true);
    r.start();
    r.step(TestAnswer::Yes);
    let report = done(r.event());
    assert_eq!(report.outcome, TestOutcome::NotSafe);
    assert_eq!(r.status(), Some(TestStatus::Failed));
    assert_eq!(r.keyboard.mode(), SHOWN_AT_START);
    let sent = r.keyboard.written().len();
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: id(),
            color: Rgb::new(1, 2, 3),
        }),
        Response::Ok
    );
    assert_eq!(r.keyboard.written().len(), sent, "and it is left alone");
}

#[test]
fn a_test_whose_window_closes_gives_the_keyboard_back() {
    let r = Rig::new();
    assert!(matches!(
        r.req(Request::StartLayoutCheck { device: id() }),
        Response::Error(_)
    ));
    r.start();
    r.step(TestAnswer::Yes);
    r.event();
    let other = Client::new();
    assert!(matches!(
        r.engine
            .request(&other, Request::StartBoardTest { device: id() }),
        Response::Error(_)
    ));
    r.engine.client_gone(r.client.id);
    assert_eq!(r.status(), Some(TestStatus::Later));
    assert_eq!(r.keyboard.mode(), SHOWN_AT_START);

    // Unplugged in the middle: the report says where.
    r.start();
    r.step(TestAnswer::Yes);
    r.event();
    r.plug(false);
    let report = done(r.event());
    assert_eq!(report.outcome, TestOutcome::Stopped);
    assert!(
        report.text.contains("disconnected during all keys red"),
        "{}",
        report.text
    );
}
