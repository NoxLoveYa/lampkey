//! Engine behavior against a scripted provider. Requests and USB events share one channel, so a request sent after
//! an event is answered after the event is handled: no test here sleeps to wait for the engine.

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use led_core::{
    BoardEvent, Cells, DeviceId, Frame, KeyId, LayoutStatus, Rgb,
    device::{DeviceEntry, DeviceStatus, Event, LayoutCheckState, Topic},
    devices_file::{DeviceKey, DevicesFile, LayoutSource},
    ipc::{Request, Response},
};
use platform::system_events::{UsbEvent, UsbId};

use super::{
    EngineConfig, EngineHandle,
    devices::DIM,
    fake::{Fake, FakeBoard, FakeFactory, PID, RecordingHost, VID, layout, spawn_engine_with},
    scene::RendererFactory,
    wait_until,
};
use crate::client::Client;

const RED: Rgb = Rgb::new(255, 0, 0);
const GREEN: Rgb = Rgb::new(0, 255, 0);
const BLUE: Rgb = Rgb::new(0, 0, 255);
/// What the sleep mode counts in here: long, so that only a test moves it on.
const UNIT: Duration = Duration::from_secs(10);
/// The profile made on first start, which every plugged board shows until another is chosen.
const DEFAULT_COLOR: Rgb = Rgb::new(0x60, 0xb6, 0xfa);

struct Rig {
    engine: EngineHandle,
    fake: Fake,
    factory: &'static FakeFactory,
    client: Client,
    dir: tempfile::TempDir,
    host: Arc<RecordingHost>,
}

fn board(key: &'static str, layout: &'static str, status: LayoutStatus) -> FakeBoard {
    FakeBoard::new(key, layout, status)
}

impl Rig {
    fn new(boards: Vec<FakeBoard>) -> Self {
        Self::start(Fake::new(boards), tempfile::tempdir().unwrap(), true)
    }

    /// Like `new`, with a renderer of the test's own instead of `test_renderer`.
    fn with_renderer(boards: Vec<FakeBoard>, renderer: RendererFactory) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::start_with(Fake::new(boards), dir, true, |config| {
            config.renderer = renderer;
        })
    }

    /// Like `new`, with a sleep mode that counts in `unit`: its fades take a thirtieth of it.
    fn with_sleep_unit(boards: Vec<FakeBoard>, unit: Duration) -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self::start_with(Fake::new(boards), dir, true, |config| {
            config.sleep_unit = unit;
        })
    }

    fn start(fake: Fake, dir: tempfile::TempDir, installed: bool) -> Self {
        Self::start_with(fake, dir, installed, |_| {})
    }

    fn start_with(
        fake: Fake,
        dir: tempfile::TempDir,
        installed: bool,
        tweak: impl FnOnce(&mut EngineConfig),
    ) -> Self {
        let cfg = dir.path().join("cfg");
        let host = Arc::new(RecordingHost::default());
        let (engine, factory) = spawn_engine_with(&fake, installed, |config| {
            config.devices_file = Some(cfg.join("devices.json"));
            config.profiles_dir = Some(cfg.join("profiles"));
            config.settings_file = Some(cfg.join("settings.json"));
            config.host = host.clone();
            config.held_check = Duration::from_millis(5);
            config.sleep_unit = UNIT;
            tweak(config);
        });
        Self {
            engine,
            fake,
            factory,
            client: Client::new(),
            dir,
            host,
        }
    }

    fn devices_file(&self) -> PathBuf {
        self.dir.path().join("cfg").join("devices.json")
    }

    /// Stops this engine and starts a new one over the same boards and the same `devices.json`.
    fn restart(self) -> Self {
        self.engine.shutdown();
        Self::start(self.fake, self.dir, true)
    }

    fn req(&self, request: Request) -> Response {
        self.engine.request(&self.client, request)
    }

    fn id(key: &str) -> DeviceId {
        DeviceId(format!("fake:{key}"))
    }

    fn usb(event: fn(UsbId) -> UsbEvent) -> UsbEvent {
        event(UsbId { vid: VID, pid: PID })
    }

    /// The event of the board `key`, with its own product id.
    fn usb_of(&self, key: &str, event: fn(UsbId) -> UsbEvent) -> UsbEvent {
        let state = self.fake.state();
        let pid = state.boards.iter().find(|b| b.key == key).unwrap().pid;
        event(UsbId { vid: VID, pid })
    }

    /// What the input window says of the key locks: all of it, for the boards with these product ids, in the round
    /// the engine asked for last.
    fn locks(&self, boards: &[(u16, &[(u8, u8)])]) {
        let round = self.host.needs.lock().unwrap().lock_round;
        self.locks_of(round, boards);
    }

    /// [`Self::locks`] as told in `round`.
    fn locks_of(&self, round: u32, boards: &[(u16, &[(u8, u8)])]) {
        self.engine.board_event(lock_event(round, boards));
        self.devices();
    }

    /// The input window says on which boards `Fn` is held, by their product ids.
    fn fn_held(&self, pids: &[u16]) {
        let boards = pids.iter().map(|&pid| (VID, pid)).collect();
        self.engine.board_event(BoardEvent::Fn { boards });
        self.devices();
    }

    /// What `present_usb` would list: every plugged fake board.
    fn present(&self) -> Option<Vec<UsbId>> {
        let state = self.fake.state();
        Some(
            state
                .boards
                .iter()
                .filter(|b| b.plugged)
                .map(|b| UsbId {
                    vid: VID,
                    pid: b.pid,
                })
                .collect(),
        )
    }

    /// Sends `event` with the list read after it.
    fn usb_event(&self, event: UsbEvent) {
        self.engine.usb(event, self.present());
    }

    /// Returns once the engine has handled the event: the SDK state must not change under a pending event.
    fn plug(&self, key: &str) {
        self.fake.set_plugged(key, true);
        self.usb_event(self.usb_of(key, UsbEvent::Arrived));
        self.devices();
    }

    fn unplug(&self, key: &str) {
        self.fake.set_plugged(key, false);
        self.usb_event(self.usb_of(key, UsbEvent::Removed));
        self.devices();
    }

    fn devices(&self) -> Vec<DeviceEntry> {
        match self.req(Request::ListDevices) {
            Response::Devices(list) => list,
            other => panic!("expected Devices, got {other:?}"),
        }
    }

    fn device(&self, key: &str) -> DeviceEntry {
        let id = Self::id(key);
        self.devices()
            .into_iter()
            .find(|d| d.id == id)
            .unwrap_or_else(|| panic!("no device {id}"))
    }

    fn events(&self) -> Vec<Event> {
        std::iter::from_fn(|| self.client.outbox.try_next())
            .filter_map(|r| match r {
                Response::Event(e) => Some(e),
                _ => None,
            })
            .collect()
    }

    fn subscribe(&self) {
        assert_eq!(self.req(Request::Subscribe(Topic::Devices)), Response::Ok);
    }

    fn colors(&self, key: &str) -> Vec<Rgb> {
        self.fake.last_write(key).expect("a write").colors
    }

    /// Polls until `done` holds; for the one thing that runs on a timer, the retry.
    fn wait_for(&self, what: &str, done: impl Fn(&Rig) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::yield_now();
        }
    }
}

fn lock_event(round: u32, boards: &[(u16, &[(u8, u8)])]) -> BoardEvent {
    let board = |&(pid, places): &(u16, &[(u8, u8)])| {
        let mut cells = Cells::default();
        places.iter().for_each(|&at| cells.insert(at));
        ((VID, pid), cells)
    };
    BoardEvent::Locks {
        round,
        boards: boards.iter().map(board).collect(),
        pressed: None,
    }
}

fn frame_of(colors: &[Rgb]) -> Frame {
    let mut frame = Frame::filled(colors.len(), Rgb::BLACK);
    frame.as_mut_slice().copy_from_slice(colors);
    frame
}

fn step_key(response: &Response) -> KeyId {
    match response {
        Response::LayoutCheck(LayoutCheckState::Step { key, .. }) => *key,
        other => panic!("expected a layout check step, got {other:?}"),
    }
}

mod calibration;
mod hid;
mod profiles;
mod providers;
mod scheduler;
mod space_bar;
mod switches;

// --- devices appear and report -------------------------------------------------------------------------------

#[test]
fn nothing_is_listed_until_usb_reports_a_matching_board() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    assert!(r.devices().is_empty());
    let other = UsbId { vid: 1, pid: 2 };
    r.engine.usb(UsbEvent::Arrived(other), Some(vec![other]));
    assert!(r.devices().is_empty());
    assert_eq!(
        r.fake.state().rescans,
        0,
        "an unrelated device wakes nobody"
    );
}

#[test]
fn a_known_board_is_ready_and_subscribers_hear_about_it() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.subscribe();
    r.plug("A");
    let dev = r.device("A");
    assert_eq!(dev.status, DeviceStatus::Ready);
    assert_eq!(dev.provider, "fake-rgb");
    assert_eq!(dev.usb, (VID, PID));
    let layout = dev.layout.clone().unwrap();
    assert_eq!(
        (layout.id.as_str(), layout.status),
        ("ansi", LayoutStatus::Exact)
    );
    assert_eq!(layout.choices.len(), 3);
    assert!(dev.caps.is_some());
    assert_eq!(r.events(), [Event::DeviceChanged(dev)]);
}

#[test]
fn guessed_and_unknown_layouts_show_their_status() {
    let r = Rig::new(vec![
        board("G", "ansi", LayoutStatus::Guessed),
        board("U", "iso", LayoutStatus::Unknown),
    ]);
    r.plug("G");
    r.plug("U");
    assert_eq!(r.device("G").status, DeviceStatus::LayoutGuessed);
    assert_eq!(r.device("U").status, DeviceStatus::UnknownModel);
}

#[test]
fn unsubscribed_clients_get_no_events() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.subscribe();
    assert_eq!(r.req(Request::Unsubscribe(Topic::Devices)), Response::Ok);
    r.plug("A");
    r.devices();
    assert!(r.events().is_empty());
}

#[test]
fn two_boards_both_light() {
    let mut b = board("B", "iso", LayoutStatus::Exact);
    b.serial = Some("B");
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact), b]);
    r.plug("A");
    r.plug("B");
    assert_eq!(r.devices().len(), 2);
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: RED
        }),
        Response::Ok
    );
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("B"),
            color: BLUE
        }),
        Response::Ok
    );
    // One profile on every keyboard: the second request replaced the first on both boards.
    assert_eq!(r.colors("A"), vec![BLUE; 4]);
    assert_eq!(r.colors("B"), vec![BLUE; 5]);
}

// --- requests ---------------------------------------------------------------------------------------------------

#[test]
fn layout_requests() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let Response::Layout(own) = r.req(Request::GetLayout {
        device: Rig::id("A"),
        layout_id: None,
    }) else {
        panic!("expected a layout")
    };
    assert_eq!(own.id, "ansi");
    let Response::Layout(other) = r.req(Request::GetLayout {
        device: Rig::id("A"),
        layout_id: Some("iso".into()),
    }) else {
        panic!("expected a layout")
    };
    assert_eq!(other.id, "iso");
    assert!(matches!(
        r.req(Request::GetLayout {
            device: Rig::id("A"),
            layout_id: Some("nope".into())
        }),
        Response::Error(_)
    ));
}

#[test]
fn static_color_fills_every_key_and_is_sent_once() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let set = Request::SetStaticColor {
        device: Rig::id("A"),
        color: GREEN,
    };
    assert_eq!(r.req(set.clone()), Response::Ok);
    assert_eq!(r.colors("A"), vec![GREEN; 4]);
    let writes = r.fake.writes_to("A").len();
    assert_eq!(r.req(set), Response::Ok);
    assert_eq!(
        r.fake.writes_to("A").len(),
        writes,
        "an unchanged frame is not sent again"
    );
}

#[test]
fn key_colors_merge_and_unknown_keys_are_ignored() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let paint = |keys: &[(KeyId, Rgb)]| Request::SetKeyColors {
        device: Rig::id("A"),
        keys: keys.iter().copied().collect::<BTreeMap<_, _>>(),
    };
    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    let d = DEFAULT_COLOR;
    assert_eq!(
        r.colors("A"),
        [RED, d, d, d],
        "painted over the active profile"
    );
    // IntlBackslash is not on this ANSI board.
    assert_eq!(
        r.req(paint(&[
            (KeyId::Space, BLUE),
            (KeyId::IntlBackslash, GREEN)
        ])),
        Response::Ok
    );
    assert_eq!(r.colors("A"), [RED, d, d, BLUE]);
}

#[test]
fn set_frame_replaces_and_get_frame_reads_it_back() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    assert_eq!(
        r.req(Request::GetFrame {
            device: Rig::id("A")
        }),
        Response::Frame(Frame::filled(4, DEFAULT_COLOR)),
        "a board nobody painted shows the active profile"
    );
    assert_eq!(
        r.fake.writes_to("A").len(),
        1,
        "plugging a board lights it with the active profile"
    );
    let frame = frame_of(&[RED, GREEN, BLUE, Rgb::WHITE]);
    assert_eq!(
        r.req(Request::SetFrame {
            device: Rig::id("A"),
            frame: frame.clone()
        }),
        Response::Ok
    );
    assert_eq!(r.colors("A"), frame.to_vec());
    assert_eq!(
        r.req(Request::GetFrame {
            device: Rig::id("A")
        }),
        Response::Frame(frame)
    );
}

#[test]
fn a_frame_of_the_wrong_size_is_refused() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let reply = r.req(Request::SetFrame {
        device: Rig::id("A"),
        frame: Frame::filled(3, RED),
    });
    assert!(
        matches!(&reply, Response::Error(m) if m.contains("3 colours") && m.contains("4 keys")),
        "{reply:?}"
    );
    assert_eq!(r.fake.writes_to("A").len(), 1, "only the plug wrote");
}

#[test]
fn unknown_devices_are_errors() {
    let r = Rig::new(vec![]);
    let ghost = DeviceId("fake:ghost".into());
    for request in [
        Request::GetLayout {
            device: ghost.clone(),
            layout_id: None,
        },
        Request::SetStaticColor {
            device: ghost.clone(),
            color: RED,
        },
        Request::SetKeyColors {
            device: ghost.clone(),
            keys: BTreeMap::new(),
        },
        Request::SetFrame {
            device: ghost.clone(),
            frame: Frame::filled(1, RED),
        },
        Request::GetFrame {
            device: ghost.clone(),
        },
        Request::SetLayoutOverride {
            device: ghost.clone(),
            layout_id: None,
        },
        Request::StartLayoutCheck {
            device: ghost.clone(),
        },
        Request::LayoutCheckAnswer {
            device: ghost.clone(),
            pressed: None,
        },
        Request::CancelLayoutCheck {
            device: ghost.clone(),
        },
    ] {
        assert!(
            matches!(r.req(request.clone()), Response::Error(m) if m.contains("no such device")),
            "{request:?}"
        );
    }
}

#[test]
fn an_sdk_error_is_reported_and_the_board_stays_ready() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r.fake.state().write_error = Some("hid timeout".into());
    let reply = r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    assert!(
        matches!(&reply, Response::Error(m) if m.contains("hid timeout")),
        "{reply:?}"
    );
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
}

#[test]
fn a_static_frame_that_failed_to_write_goes_out_at_the_next_request() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r.fake.state().write_error = Some("hid timeout".into());
    let set = Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    };
    assert!(matches!(r.req(set), Response::Error(_)));
    // Still failing: asking again neither reports the old error nor writes.
    assert!(matches!(r.req(Request::ListDevices), Response::Devices(_)));
    let writes = r.fake.writes_to("A").len();

    r.fake.state().write_error = None;
    r.devices();
    assert_eq!(r.colors("A"), vec![RED; 4], "the frame the user set");
    assert!(r.fake.last_write("A").unwrap().still);
    assert_eq!(r.fake.writes_to("A").len(), writes + 1);
    r.devices();
    assert_eq!(r.fake.writes_to("A").len(), writes + 1, "sent once");
}

// --- unplug and replug -------------------------------------------------------------------------------------

#[test]
fn replug_sends_the_kept_frame_again() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.subscribe();
    r.plug("A");
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    r.events();

    r.unplug("A");
    assert_eq!(r.device("A").status, DeviceStatus::Disconnected);
    assert!(matches!(
        r.events().as_slice(),
        [Event::DeviceChanged(e)] if e.status == DeviceStatus::Disconnected
    ));

    // Painting while unplugged is kept, not sent.
    let writes = r.fake.writes_to("A").len();
    let keys = BTreeMap::from([(KeyId::KeyA, BLUE)]);
    assert_eq!(
        r.req(Request::SetKeyColors {
            device: Rig::id("A"),
            keys
        }),
        Response::Ok
    );
    assert_eq!(r.fake.writes_to("A").len(), writes);

    r.plug("A");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.colors("A"), [BLUE, RED, RED, RED]);
    assert_eq!(r.fake.writes_to("A").len(), writes + 1);
    assert!(matches!(
        r.events().last(),
        Some(Event::DeviceChanged(e)) if e.status == DeviceStatus::Ready
    ));
}

#[test]
fn a_failed_write_marks_the_board_disconnected_before_usb_says_so() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r.fake.set_plugged("A", false);
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: GREEN
        }),
        Response::Ok,
        "the frame is kept for the replug"
    );
    assert_eq!(r.device("A").status, DeviceStatus::Disconnected);
    r.plug("A");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.colors("A"), vec![GREEN; 4]);
}

#[test]
fn a_failed_write_with_the_board_still_plugged_is_retried_without_a_usb_event() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r.fake.state().drop_writes = 1;
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: GREEN
        }),
        Response::Ok
    );
    // Nothing is plugged or unplugged: only the engine's own retry can bring the board back.
    r.wait_for("the board to be ready again", |r| {
        r.device("A").status == DeviceStatus::Ready
    });
    assert_eq!(r.colors("A"), vec![GREEN; 4]);
}

#[test]
fn a_board_inserted_ahead_in_the_enumeration_keeps_its_identity() {
    let mut a = board("A", "ansi", LayoutStatus::Exact);
    a.serial = None; // keyed by position only
    let mut b = board("B", "ansi", LayoutStatus::Exact);
    b.serial = None;
    b.pid = PID | 2; // another model of the family
    let r = Rig::new(vec![a, b]);
    r.plug("A");
    r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("iso".into()),
    });
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    let key = DeviceKey::new((VID, PID), None, 0);
    assert_eq!(remembered(&r).find(&key).unwrap().layout_id, "iso");

    // B joins the SDK's list ahead of A.
    r.fake.state().boards.swap(0, 1);
    r.plug("B");
    assert_eq!(r.devices().len(), 2);
    let a = r.device("A");
    assert_eq!(
        a.layout.unwrap().id,
        "iso",
        "the remembered layout still applies"
    );
    assert_eq!(
        r.req(Request::GetFrame {
            device: Rig::id("A")
        }),
        Response::Frame(Frame::filled(5, RED))
    );
    assert_eq!(r.colors("A"), vec![RED; 5]);
}

#[test]
fn a_board_plugged_in_later_does_not_dim_the_first() {
    let mut b = board("B", "ansi", LayoutStatus::Exact);
    b.serial = Some("B");
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact), b]);
    r.plug("A");
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    r.plug("B");
    // A rescan may reset the vendor lighting, so the first board is sent its frame again.
    assert_eq!(r.colors("A"), vec![RED; 4]);
    assert_eq!(r.device("B").status, DeviceStatus::Ready);
}

#[test]
fn a_board_the_sdk_lists_late_is_found_by_the_retry() {
    let mut late = board("A", "ansi", LayoutStatus::Exact);
    late.lag = 3;
    let r = Rig::new(vec![late]);
    r.plug("A");
    r.wait_for("the board to be listed", |r| !r.devices().is_empty());
    assert!(r.fake.state().rescans >= 4);
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
}

#[test]
fn the_retry_gives_up_and_goes_quiet() {
    let mut never = board("A", "ansi", LayoutStatus::Exact);
    never.lag = u32::MAX;
    let r = Rig::new(vec![never]);
    r.plug("A");
    // One scan for the event and 20 retries (see `spawn_engine`).
    r.wait_for("the last retry", |r| r.fake.state().rescans >= 21);
    r.devices();
    assert_eq!(r.fake.state().rescans, 21, "no timer is left running");
}

// --- missing SDK -------------------------------------------------------------------------------------------

#[test]
fn a_board_without_its_sdk_shows_as_sdk_missing_until_it_leaves() {
    let fake = Fake::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    let r = Rig::start(fake, tempfile::tempdir().unwrap(), false);
    r.subscribe();
    r.fake.set_plugged("A", true);
    r.usb_event(Rig::usb(UsbEvent::Arrived));
    let list = r.devices();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, DeviceStatus::SdkMissing);
    assert!(list[0].layout.is_none() && list[0].caps.is_none());
    assert_eq!(list[0].usb, (VID, PID));
    let reply = r.req(Request::SetStaticColor {
        device: list[0].id.clone(),
        color: RED,
    });
    assert!(
        matches!(&reply, Response::Error(m) if m.contains("not installed")),
        "{reply:?}"
    );
    r.events();

    r.fake.set_plugged("A", false);
    r.usb_event(Rig::usb(UsbEvent::Removed));
    assert!(r.devices().is_empty());
    assert_eq!(r.events(), [Event::DeviceRemoved(list[0].id.clone())]);
    assert!(
        !r.factory
            .installed
            .load(std::sync::atomic::Ordering::SeqCst)
    );
}

#[test]
fn a_placeholder_shows_the_base_pid_a_ready_board_would() {
    let mut a = board("A", "ansi", LayoutStatus::Exact);
    a.pid = PID | 1; // gamepad mode of the same model
    let r = Rig::start(Fake::new(vec![a]), tempfile::tempdir().unwrap(), false);
    r.fake.set_plugged("A", true);
    r.usb_event(Rig::usb(UsbEvent::Arrived));
    let list = r.devices();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].usb, (VID, PID));
    assert_eq!(
        list[0].id,
        DeviceId(format!("fake-rgb:{VID:04x}:{PID:04x}:usb"))
    );
}

// --- remembered layouts ------------------------------------------------------------------------------------

fn remembered(r: &Rig) -> DevicesFile {
    DevicesFile::from_json(&fs::read_to_string(r.devices_file()).unwrap()).unwrap()
}

fn key_a() -> DeviceKey {
    DeviceKey::new((VID, PID), Some("A"), 0)
}

#[test]
fn an_override_is_applied_remembered_and_restored_after_a_restart() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.subscribe();
    r.plug("A");
    assert_eq!(r.device("A").status, DeviceStatus::LayoutGuessed);
    r.events();

    assert_eq!(
        r.req(Request::SetLayoutOverride {
            device: Rig::id("A"),
            layout_id: Some("iso".into())
        }),
        Response::Ok
    );
    let dev = r.device("A");
    assert_eq!(dev.status, DeviceStatus::Ready);
    let layout = dev.layout.clone().unwrap();
    assert_eq!(
        (layout.id.as_str(), layout.status),
        ("iso", LayoutStatus::UserOverride)
    );
    assert_eq!(r.events(), [Event::DeviceChanged(dev)]);
    let file = remembered(&r);
    let saved = file.find(&key_a()).expect("saved");
    assert_eq!(
        (saved.layout_id.as_str(), saved.source),
        ("iso", LayoutSource::Manual)
    );

    // A new daemon run knows the board's layout from the first listing, no check needed.
    let r = r.restart();
    r.plug("A");
    let dev = r.device("A");
    assert_eq!(dev.status, DeviceStatus::Ready);
    assert_eq!(dev.layout.unwrap().id, "iso");
}

#[test]
fn clearing_the_override_returns_to_the_detected_layout_and_forgets_it() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("jis".into()),
    });
    assert_eq!(
        r.req(Request::SetLayoutOverride {
            device: Rig::id("A"),
            layout_id: None
        }),
        Response::Ok
    );
    let dev = r.device("A");
    assert_eq!(dev.status, DeviceStatus::LayoutGuessed);
    assert_eq!(dev.layout.unwrap().id, "ansi");
    assert!(remembered(&r).devices.is_empty());
}

#[test]
fn only_a_layout_of_the_board_can_be_chosen() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    let reply = r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("wooting-two-he-iso".into()),
    });
    assert!(matches!(reply, Response::Error(_)));
    assert!(
        !r.devices_file().exists(),
        "nothing is saved for a refused choice"
    );
}

#[test]
fn a_layout_that_holds_is_not_answered_as_refused_when_it_cannot_be_saved() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    // A folder where the file goes: it cannot be written.
    fs::create_dir_all(r.devices_file()).unwrap();
    let reply = r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("iso".into()),
    });
    assert!(
        matches!(&reply, Response::Applied(m) if m.contains("not saved")),
        "{reply:?}"
    );
    assert_eq!(r.device("A").layout.unwrap().id, "iso");
}

#[test]
fn a_changed_layout_keeps_the_colors_of_the_keys_both_have() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    r.req(Request::SetFrame {
        device: Rig::id("A"),
        frame: frame_of(&[RED, GREEN, BLUE, Rgb::WHITE]),
    });
    r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("iso".into()),
    });
    let write = r.fake.last_write("A").unwrap();
    assert_eq!(write.layout, "iso");
    // iso: KeyA, KeyZ, Enter, IntlBackslash, Space
    assert_eq!(write.colors, [RED, GREEN, BLUE, Rgb::BLACK, Rgb::WHITE]);
}

#[test]
fn a_corrupt_devices_file_does_not_stop_the_engine() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cfg").join("devices.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "][").unwrap();
    let r = Rig::start(
        Fake::new(vec![board("A", "ansi", LayoutStatus::Exact)]),
        dir,
        true,
    );
    r.plug("A");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert!(file.with_file_name("devices.json.bad").exists());
}

// --- layout check ------------------------------------------------------------------------------------------

fn start_check(r: &Rig) -> Response {
    r.req(Request::StartLayoutCheck {
        device: Rig::id("A"),
    })
}

fn answer(r: &Rig, pressed: Option<KeyId>) -> Response {
    r.req(Request::LayoutCheckAnswer {
        device: Rig::id("A"),
        pressed,
    })
}

#[test]
fn the_check_lights_one_key_at_a_time_and_finds_the_layout() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    let first = start_check(&r);
    assert_eq!(
        first,
        Response::LayoutCheck(LayoutCheckState::Step {
            step: 1,
            of: 2,
            key: KeyId::IntlBackslash,
            layout_id: "iso".into(),
        })
    );
    // Only the ISO layout has the key, so the board is addressed through it: that key bright, the rest dim.
    let lit = r.fake.last_write("A").unwrap();
    assert_eq!(lit.layout, "iso");
    assert_eq!(lit.colors, [DIM, DIM, DIM, Rgb::WHITE, DIM]);

    // "No key is lit" rules ISO out; the next key is a JIS one.
    let second = answer(&r, None);
    assert_eq!(step_key(&second), KeyId::IntlYen);
    assert_eq!(r.fake.last_write("A").unwrap().layout, "jis");

    let done = answer(&r, Some(KeyId::IntlYen));
    assert!(
        matches!(&done, Response::LayoutCheck(LayoutCheckState::Done { layout_id, .. }) if layout_id == "jis"),
        "{done:?}"
    );
    // The board shows the active profile again; nothing is handed back to the vendor.
    assert!(r.fake.state().restored.is_empty());
    assert_eq!(r.fake.state().released, 0);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn a_check_that_cannot_light_its_next_key_gives_the_board_back() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    start_check(&r);
    r.fake.state().write_error = Some("hid timeout".into());
    assert!(matches!(answer(&r, None), Response::Error(_)));
    r.fake.state().write_error = None;
    r.devices();
    r.devices();
    assert_eq!(r.colors("A"), vec![RED; 4], "the frame the user set");
}

#[test]
fn a_confirmed_check_result_is_stored_as_a_check() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    start_check(&r);
    let done = answer(&r, Some(KeyId::IntlBackslash));
    assert!(
        matches!(&done, Response::LayoutCheck(LayoutCheckState::Done { layout_id, .. }) if layout_id == "iso")
    );
    assert!(
        !r.devices_file().exists(),
        "the GUI confirms with an override first"
    );
    r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("iso".into()),
    });
    assert_eq!(
        remembered(&r).find(&key_a()).unwrap().source,
        LayoutSource::Check
    );
}

#[test]
fn the_check_restores_the_users_frame_when_it_ends() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: BLUE,
    });
    start_check(&r);
    // Painting during the check is kept but not shown over the lit key.
    let writes = r.fake.writes_to("A").len();
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: GREEN,
    });
    assert_eq!(r.fake.writes_to("A").len(), writes);

    assert_eq!(
        r.req(Request::CancelLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Ok
    );
    let back = r.fake.last_write("A").unwrap();
    assert_eq!(
        (back.layout.as_str(), back.colors),
        ("ansi", vec![GREEN; 4])
    );
    assert_eq!(
        r.fake.state().released,
        0,
        "a painted board is not handed back to the vendor"
    );
    assert!(r.fake.state().restored.is_empty());
}

#[test]
fn cancel_puts_the_profile_back_and_ends_the_check() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    start_check(&r);
    assert_eq!(
        r.req(Request::CancelLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Ok
    );
    assert!(r.fake.state().restored.is_empty());
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
    assert!(matches!(answer(&r, None), Response::Error(m) if m.contains("no layout check")));
    // Cancelling again is harmless.
    assert_eq!(
        r.req(Request::CancelLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Ok
    );
    assert!(r.fake.state().restored.is_empty());
    assert_eq!(r.fake.state().released, 0);

    // The board still works afterwards.
    let writes = r.fake.writes_to("A").len();
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: RED
        }),
        Response::Ok
    );
    assert_eq!(r.fake.writes_to("A").len(), writes + 1);
    assert_eq!(r.colors("A"), vec![RED; 4]);
}

#[test]
fn ending_a_check_rewrites_only_that_board() {
    let r = Rig::new(vec![
        board("A", "ansi", LayoutStatus::Guessed),
        board("B", "ansi", LayoutStatus::Exact),
    ]);
    r.plug("A");
    r.plug("B");
    r.req(Request::SetStaticColor {
        device: Rig::id("B"),
        color: BLUE,
    });
    let b_writes = r.fake.writes_to("B").len();
    start_check(&r);
    r.req(Request::CancelLayoutCheck {
        device: Rig::id("A"),
    });
    assert!(r.fake.state().restored.is_empty());
    assert_eq!(r.fake.state().released, 0);
    assert_eq!(r.fake.writes_to("B").len(), b_writes, "B was not rewritten");
}

#[test]
fn indistinguishable_layouts_end_inconclusive() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    {
        use KeyId::*;
        r.fake.state().layouts.push(layout(
            "iso-twin",
            led_core::LayoutVariant::IsoSplit,
            &[KeyA, KeyZ, Enter, IntlBackslash, Space],
        ));
    }
    r.plug("A");
    start_check(&r);
    assert_eq!(
        answer(&r, Some(KeyId::IntlBackslash)),
        Response::LayoutCheck(LayoutCheckState::Inconclusive)
    );
}

#[test]
fn a_gui_that_disconnects_mid_check_cancels_it() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    start_check(&r);
    r.engine.client_gone(r.client.id);
    // The next request is answered after the cancel was handled.
    let other = Client::new();
    assert!(matches!(
        r.engine.request(&other, Request::LayoutCheckAnswer { device: Rig::id("A"), pressed: None }),
        Response::Error(m) if m.contains("no layout check")
    ));
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4], "the profile is back");
}

#[test]
fn a_second_client_cannot_start_a_check_over_a_running_one() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    let first = start_check(&r);
    let other = Client::new();
    let reply = r.engine.request(
        &other,
        Request::StartLayoutCheck {
            device: Rig::id("A"),
        },
    );
    assert!(
        matches!(&reply, Response::Error(m) if m.contains("already running")),
        "{reply:?}"
    );
    // The owner's check goes on, and the owner may restart it.
    assert_eq!(start_check(&r), first);
}

#[test]
fn layouts_are_only_served_when_the_board_offers_them() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    for id in ["generic-255x255", "generic-32x32", "some/other"] {
        let reply = r.req(Request::GetLayout {
            device: Rig::id("A"),
            layout_id: Some(id.into()),
        });
        assert!(
            matches!(&reply, Response::Error(m) if m.contains("not a layout of this keyboard")),
            "{id}: {reply:?}"
        );
    }
    // The detected layout and every choice are served.
    for id in ["ansi", "iso", "jis"] {
        let reply = r.req(Request::GetLayout {
            device: Rig::id("A"),
            layout_id: Some(id.into()),
        });
        assert!(matches!(&reply, Response::Layout(l) if l.id == id), "{id}");
    }
}

#[test]
fn a_running_check_survives_another_board_plugging_in() {
    let mut b = board("B", "ansi", LayoutStatus::Exact);
    b.serial = Some("B");
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed), b]);
    r.plug("A");
    let Response::LayoutCheck(LayoutCheckState::Step { key, .. }) = start_check(&r) else {
        panic!("expected a step")
    };
    let rescans = r.fake.state().rescans;
    let writes = r.fake.writes_to("A").len();
    r.plug("B");
    assert!(r.fake.state().rescans > rescans, "B needed a rescan");
    // The rescan may have reset A's lighting: its key is lit again.
    assert_eq!(r.fake.writes_to("A").len(), writes + 1);
    let lit = r.fake.last_write("A").unwrap();
    let on = lit.colors.iter().position(|c| *c == Rgb::WHITE).unwrap();
    let layout = r
        .fake
        .state()
        .layouts
        .iter()
        .find(|l| l.id == lit.layout)
        .cloned();
    assert_eq!(layout.unwrap().keys[on].id, key);
    // And the check is still answerable.
    assert!(matches!(
        answer(&r, Some(key)),
        Response::LayoutCheck(LayoutCheckState::Done { .. })
    ));
}

#[test]
fn no_rescan_when_the_sdk_already_lists_every_board_usb_shows() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let rescans = r.fake.state().rescans;
    // The board only changed its PID (gamepad mode): same count, nothing to rescan.
    let moved = UsbId {
        vid: VID,
        pid: PID | 1,
    };
    r.engine.usb(UsbEvent::Arrived(moved), Some(vec![moved]));
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.fake.state().rescans, rescans);
}

#[test]
fn a_check_cannot_start_on_a_board_that_is_not_there() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    r.plug("A");
    r.unplug("A");
    assert!(matches!(start_check(&r), Response::Error(m) if m.contains("not connected")));
}

// --- shutdown ----------------------------------------------------------------------------------------------

#[test]
fn quit_releases_every_provider_once() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    assert_eq!(r.fake.state().released, 0);
    r.engine.shutdown();
    assert_eq!(r.fake.state().released, 1);
    r.engine.shutdown(); // safe to repeat
    assert_eq!(r.fake.state().released, 1);
    assert!(
        matches!(r.req(Request::ListDevices), Response::Error(m) if m.contains("shutting down"))
    );
}

#[test]
fn a_provider_that_never_loaded_is_not_released() {
    let fake = Fake::new(vec![]);
    let r = Rig::start(fake, tempfile::tempdir().unwrap(), true);
    r.engine.shutdown();
    assert_eq!(r.fake.state().released, 0);
}
