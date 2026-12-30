//! IPC server: per client one thread reads requests and one writes replies and events.

use std::{
    io::{self, Read, Write},
    sync::Arc,
    thread,
    time::Duration,
};

use led_core::{
    APP_VERSION,
    device::Topic,
    ipc::{IpcError, PROTOCOL, Request, Response, read_frame, write_frame},
};
use platform::ipc::{IpcListener, IpcStream};

use crate::{
    client::{Client, Outbox},
    engine::EngineHandle,
    gui_launcher::OpenGui,
};

/// Pause after a failed `accept`; it doubles with every failure in a row.
const ACCEPT_BACKOFF_START: Duration = Duration::from_secs(1);
const ACCEPT_BACKOFF_MAX: Duration = Duration::from_secs(60);
/// Longest client `app_version` that reaches the log.
const LOGGED_VERSION_CHARS: usize = 64;

fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(ACCEPT_BACKOFF_MAX)
}

pub fn serve(
    listener: IpcListener,
    opener: Arc<impl OpenGui + Send + Sync + 'static>,
    engine: EngineHandle,
) {
    if cfg!(feature = "smoke-clients") {
        log::warn!("built with smoke-clients: every program gets the keyboard's frames and keys");
    }
    let mut failures = 0u32;
    let mut backoff = ACCEPT_BACKOFF_START;
    loop {
        match listener.accept() {
            Ok(stream) => {
                if failures > 0 {
                    log::info!("ipc accept works again after {failures} failures");
                    failures = 0;
                    backoff = ACCEPT_BACKOFF_START;
                }
                let opener = Arc::clone(&opener);
                let engine = engine.clone();
                let spawned = thread::Builder::new()
                    .name("lampkey-ipc-client".into())
                    .spawn(move || {
                        let own_program = own_program(&stream);
                        let (reader, writer) = platform::ipc::split(stream);
                        match run_client(reader, writer, own_program, opener.as_ref(), &engine) {
                            Ok(()) => log::debug!("ipc client left"),
                            Err(e) => log::warn!("ipc client dropped: {e}"),
                        }
                    });
                if let Err(e) = spawned {
                    log::error!("cannot start an ipc client thread: {e}");
                }
            }
            Err(e) => {
                failures += 1;
                if failures == 1 {
                    log::error!("ipc accept failed: {e}; retrying with a growing pause");
                } else {
                    log::debug!("ipc accept failed again ({failures} in a row): {e}");
                }
                thread::sleep(backoff); // error path only; avoids a hot loop
                backoff = next_backoff(backoff);
            }
        }
    }
}

/// Whether this client may get frames and keys: Lampkey's own window, which runs the daemon's executable. A client
/// that cannot be identified may not.
fn own_program(stream: &IpcStream) -> bool {
    // The hardware smoke tools are programs of their own.
    if cfg!(feature = "smoke-clients") {
        return true;
    }
    platform::ipc::peer_is_this_program(stream).unwrap_or_else(|e| {
        log::warn!("cannot tell which program is on the pipe: {e}");
        false
    })
}

/// Serves one GUI until it leaves: this thread reads and answers, a second one writes what is queued for the client.
fn run_client<R: Read, W: Write + Send + 'static>(
    mut reader: R,
    writer: W,
    own_program: bool,
    opener: &impl OpenGui,
    engine: &EngineHandle,
) -> Result<(), IpcError> {
    let client = Client::new();
    let outbox = Arc::clone(&client.outbox);
    thread::Builder::new()
        .name("lampkey-ipc-writer".into())
        .spawn(move || write_loop(&outbox, writer))?;
    let result = handle_client(&mut reader, &client, own_program, opener, engine);
    client.outbox.close();
    engine.client_gone(client.id);
    result
}

/// Writes queued messages until the outbox closes or the client stops reading.
fn write_loop(outbox: &Outbox, mut writer: impl Write) {
    while let Some(message) = outbox.next() {
        if let Err(e) = write_frame(&mut writer, &message) {
            log::debug!("ipc write failed: {e}");
            outbox.close();
            return;
        }
    }
}

/// Answers requests until the client closes the pipe.
fn handle_client(
    reader: &mut impl Read,
    client: &Client,
    own_program: bool,
    opener: &impl OpenGui,
    engine: &EngineHandle,
) -> Result<(), IpcError> {
    let mut spoken = None;
    loop {
        let request = match read_frame(reader) {
            Ok(request) => request,
            Err(IpcError::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe
                ) =>
            {
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        client.outbox.push_reply(answer(
            request,
            client,
            own_program,
            opener,
            engine,
            &mut spoken,
        ));
    }
}

/// Text of an untrusted string that is safe to log: quoted, escaped and cut short.
fn loggable(text: &str) -> String {
    format!(
        "{:?}",
        text.chars().take(LOGGED_VERSION_CHARS).collect::<String>()
    )
}

/// `spoken` is the protocol of the client's last `Hello`; every other request before the first one is refused. A
/// client of another protocol may only ask for the window, which is what a second launch does: it could not read the
/// answers to the rest, and would change things it then shows wrong.
fn answer(
    request: Request,
    client: &Client,
    own_program: bool,
    opener: &impl OpenGui,
    engine: &EngineHandle,
    spoken: &mut Option<u32>,
) -> Response {
    if !matches!(request, Request::Hello { .. }) {
        match *spoken {
            None => return Response::Error("send Hello first".into()),
            Some(protocol) if protocol != PROTOCOL && !matches!(request, Request::OpenGui) => {
                return Response::Error("Restart Lampkey to finish its update.".into());
            }
            Some(_) => {}
        }
    }
    match request {
        Request::Hello {
            protocol,
            app_version,
        } => {
            *spoken = Some(protocol);
            if protocol != PROTOCOL || app_version != APP_VERSION {
                log::warn!(
                    "client speaks protocol {protocol}, version {}",
                    loggable(&app_version)
                );
            }
            // Always reply with our own versions; the client decides what to do on a mismatch.
            Response::Hello {
                protocol: PROTOCOL,
                app_version: APP_VERSION.to_owned(),
            }
        }
        Request::OpenGui => match opener.open() {
            Ok(()) => Response::Ok,
            Err(e) => Response::Error(format!("cannot open the GUI: {e}")),
        },
        // Everything that carries frames or keys: a frame shows what a reactive look was told.
        Request::Subscribe(Topic::Preview)
        | Request::GetFrame { .. }
        | Request::ShowLabels { .. }
            if !own_program =>
        {
            Response::Error("only Lampkey's window gets frames and keys".into())
        }
        device_request => engine.request(client, device_request),
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, io::Cursor};

    use led_core::LayoutStatus;

    use super::*;
    use crate::engine::fake::{Fake, FakeBoard, spawn_engine};

    struct CountingOpener(Cell<u32>, bool);

    impl OpenGui for CountingOpener {
        fn open(&self) -> io::Result<()> {
            self.0.set(self.0.get() + 1);
            if self.1 {
                Err(io::Error::other("boom"))
            } else {
                Ok(())
            }
        }
    }

    fn engine() -> EngineHandle {
        let fake = Fake::new(vec![FakeBoard::new("A", "ansi", LayoutStatus::Exact)]);
        spawn_engine(&fake, true, None).0
    }

    /// Feeds requests in, collects the replies.
    fn run(requests: &[Request], opener: &CountingOpener) -> (Vec<Response>, Result<(), IpcError>) {
        let mut input = Vec::new();
        for r in requests {
            write_frame(&mut input, r).unwrap();
        }
        let client = Client::new();
        let result = handle_client(&mut Cursor::new(input), &client, true, opener, &engine());
        let replies = std::iter::from_fn(|| client.outbox.try_next()).collect();
        (replies, result)
    }

    fn hello() -> Request {
        Request::Hello {
            protocol: PROTOCOL,
            app_version: APP_VERSION.into(),
        }
    }

    #[test]
    fn hello_then_open_gui() {
        let opener = CountingOpener(Cell::new(0), false);
        let (replies, result) = run(&[hello(), Request::OpenGui], &opener);
        assert!(result.is_ok(), "client EOF ends the loop cleanly");
        assert_eq!(
            replies,
            [
                Response::Hello {
                    protocol: PROTOCOL,
                    app_version: APP_VERSION.into()
                },
                Response::Ok
            ]
        );
        assert_eq!(opener.0.get(), 1);
    }

    /// An older window would change things and then fail to read the answer. A second launch still opens the window.
    #[test]
    fn another_protocol_gets_our_versions_and_may_only_open_the_window() {
        let opener = CountingOpener(Cell::new(0), false);
        let other = |protocol| Request::Hello {
            protocol,
            app_version: "0.0.0-other".into(),
        };
        let mut requests = vec![other(PROTOCOL - 1)];
        requests.extend(profile_requests());
        requests.extend([Request::ListDevices, Request::OpenGui]);
        // Another version of the app with the same protocol may do everything.
        requests.extend([other(PROTOCOL), Request::ListDevices]);
        let (replies, _) = run(&requests, &opener);

        let ours = Response::Hello {
            protocol: PROTOCOL,
            app_version: APP_VERSION.into(),
        };
        assert_eq!(replies.len(), requests.len());
        assert_eq!(replies[0], ours);
        let (refused, rest) = replies[1..].split_at(replies.len() - 4);
        for (reply, request) in refused.iter().zip(&requests[1..]) {
            assert!(
                matches!(reply, Response::Error(m) if m.contains("Restart Lampkey")),
                "{request:?}: {reply:?}"
            );
        }
        assert_eq!(rest, [Response::Ok, ours, Response::Devices(vec![])]);
        assert_eq!(opener.0.get(), 1);
    }

    #[test]
    fn open_failure_is_reported_not_fatal() {
        let opener = CountingOpener(Cell::new(0), true);
        let (replies, result) = run(&[hello(), Request::OpenGui], &opener);
        assert!(result.is_ok());
        assert!(matches!(&replies[..], [_, Response::Error(m)] if m.contains("boom")));
    }

    #[test]
    fn requests_before_hello_are_refused() {
        let opener = CountingOpener(Cell::new(0), false);
        let (replies, result) = run(&[Request::OpenGui], &opener);
        assert!(result.is_ok());
        assert!(matches!(&replies[..], [Response::Error(m)] if m.contains("Hello")));
        assert_eq!(opener.0.get(), 0, "the GUI must not start");
    }

    #[test]
    fn device_requests_before_hello_are_refused() {
        let opener = CountingOpener(Cell::new(0), false);
        let (replies, result) = run(
            &[Request::ListDevices, Request::Subscribe(Topic::Devices)],
            &opener,
        );
        assert!(result.is_ok());
        assert!(
            matches!(&replies[..], [Response::Error(a), Response::Error(b)] if a.contains("Hello") && b.contains("Hello"))
        );
    }

    /// One of every protocol 3 request.
    fn profile_requests() -> Vec<Request> {
        use led_core::{Profile, ProfileId, Settings};
        let id = || ProfileId::new("p1").unwrap();
        let profile = || Profile::new(id(), "Gaming");
        vec![
            Request::Subscribe(Topic::Preview),
            Request::Unsubscribe(Topic::Preview),
            Request::Subscribe(Topic::Profiles),
            Request::Unsubscribe(Topic::Profiles),
            Request::ListProfiles,
            Request::GetProfile { id: id() },
            Request::RenameProfile {
                id: id(),
                name: "n".into(),
            },
            Request::DeleteProfile { id: id() },
            Request::SetActiveProfile { id: id() },
            Request::ImportProfile { json: "{}".into() },
            Request::SaveProfile(profile()),
            Request::PreviewProfile(profile()),
            Request::RevertProfile,
            Request::GetSettings,
            Request::SetSettings(Settings::default()),
        ]
    }

    #[test]
    fn profile_requests_before_hello_are_refused() {
        let opener = CountingOpener(Cell::new(0), false);
        let requests = profile_requests();
        let (replies, result) = run(&requests, &opener);
        assert!(result.is_ok());
        assert_eq!(replies.len(), requests.len());
        assert!(
            replies
                .iter()
                .all(|r| matches!(r, Response::Error(m) if m.contains("Hello")))
        );
    }

    #[test]
    fn profile_requests_after_hello_reach_the_engine() {
        let opener = CountingOpener(Cell::new(0), false);
        let mut requests = vec![hello()];
        requests.extend(profile_requests());
        let (replies, _) = run(&requests, &opener);
        assert_eq!(replies.len(), requests.len());
        assert!(matches!(replies[0], Response::Hello { .. }));
        assert!(
            replies[1..]
                .iter()
                .all(|r| !matches!(r, Response::Error(m) if m.contains("not supported")))
        );
    }

    #[test]
    fn device_requests_after_hello_reach_the_engine() {
        let opener = CountingOpener(Cell::new(0), false);
        let (replies, _) = run(
            &[
                hello(),
                Request::ListDevices,
                Request::Subscribe(Topic::Devices),
            ],
            &opener,
        );
        assert!(
            matches!(&replies[..], [Response::Hello { .. }, Response::Devices(d), Response::Ok] if d.is_empty())
        );
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let mut pause = ACCEPT_BACKOFF_START;
        let mut seen = Vec::new();
        for _ in 0..9 {
            seen.push(pause.as_secs());
            pause = next_backoff(pause);
        }
        assert_eq!(seen, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    }

    #[test]
    fn logged_version_is_quoted_escaped_and_cut() {
        assert_eq!(loggable("0.1.0"), "\"0.1.0\"");
        assert_eq!(loggable("a\nb"), "\"a\\nb\"");
        let long = "x".repeat(500);
        assert_eq!(loggable(&long).len(), 64 + 2);
    }

    /// The same server over a real named pipe, one engine and one fake provider per test.
    #[cfg(windows)]
    mod pipe {
        use std::{
            collections::BTreeMap,
            sync::atomic::{AtomicU32, Ordering},
        };

        use led_core::{
            DeviceId, Frame, KeyId, Rgb,
            device::{DeviceStatus, Event, LayoutCheckState},
        };
        use platform::{
            ipc::{self, IpcHalf},
            system_events::{UsbEvent, UsbId},
        };

        use super::*;
        use crate::engine::fake::{PID, RecordingHost, VID, spawn_engine_with};

        #[derive(Default)]
        struct Opened(AtomicU32);

        impl OpenGui for Opened {
            fn open(&self) -> io::Result<()> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }

        struct Rig {
            fake: Fake,
            engine: EngineHandle,
            opened: Arc<Opened>,
            host: Arc<RecordingHost>,
            label: String,
        }

        impl Rig {
            fn new(installed: bool) -> Self {
                static NEXT: AtomicU32 = AtomicU32::new(0);
                let label = format!(
                    "daemon-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::SeqCst)
                );
                let fake = Fake::new(vec![FakeBoard::new("A", "ansi", LayoutStatus::Guessed)]);
                let host = Arc::new(RecordingHost::default());
                let engine = spawn_engine_with(&fake, installed, |config| {
                    config.host = host.clone();
                })
                .0;
                let opened = Arc::new(Opened::default());
                let listener = ipc::bind_labeled(Some(&label)).unwrap();
                thread::spawn({
                    let (opened, engine) = (Arc::clone(&opened), engine.clone());
                    move || serve(listener, opened, engine)
                });
                Self {
                    fake,
                    engine,
                    opened,
                    host,
                    label,
                }
            }

            fn connect(&self) -> Wire {
                let (reader, writer) = ipc::split(ipc::connect_labeled(Some(&self.label)).unwrap());
                Wire { reader, writer }
            }

            fn usb(&self, plugged: bool) {
                self.fake.set_plugged("A", plugged);
                let id = UsbId { vid: VID, pid: PID };
                let event = if plugged {
                    UsbEvent::Arrived(id)
                } else {
                    UsbEvent::Removed(id)
                };
                self.engine
                    .usb(event, Some(if plugged { vec![id] } else { vec![] }));
            }
        }

        struct Wire {
            reader: IpcHalf,
            writer: IpcHalf,
        }

        impl Wire {
            fn send(&mut self, request: &Request) {
                write_frame(&mut self.writer, request).unwrap();
            }

            /// Sends `request` and returns its reply; events that arrive first are skipped.
            fn call(&mut self, request: Request) -> Response {
                self.send(&request);
                loop {
                    match read_frame(&mut self.reader).unwrap() {
                        Response::Event(_) => {}
                        reply => return reply,
                    }
                }
            }

            fn next_event(&mut self) -> Event {
                match read_frame(&mut self.reader).unwrap() {
                    Response::Event(event) => event,
                    other => panic!("expected an event, got {other:?}"),
                }
            }

            /// The next ActiveProfile event; other events on the way are skipped.
            fn next_active(&mut self) -> Event {
                loop {
                    let event = self.next_event();
                    if matches!(event, Event::ActiveProfile(_)) {
                        return event;
                    }
                }
            }

            fn hello(&mut self) {
                assert!(matches!(self.call(hello()), Response::Hello { .. }));
            }
        }

        fn id() -> DeviceId {
            DeviceId("fake:A".into())
        }

        const CLIENT_PIPE: &str = "LAMPKEY_TEST_CLIENT_PIPE";
        const CLIENT_EXPECTS: &str = "LAMPKEY_TEST_CLIENT_EXPECTS";

        /// The client of the two tests below, in a process of its own: they run this test binary, or a copy of it.
        #[test]
        #[ignore = "started by the tests of who gets frames and keys"]
        fn client_process() {
            let label = std::env::var(CLIENT_PIPE).expect("started by another test");
            let expects = std::env::var(CLIENT_EXPECTS).unwrap();
            let (reader, writer) = ipc::split(ipc::connect_labeled(Some(&label)).unwrap());
            let mut wire = Wire { reader, writer };
            wire.hello();
            wire.send(&Request::Subscribe(Topic::Preview));
            // Read as they come: a refused client must not be sent an event either.
            let subscribed: Response = read_frame(&mut wire.reader).unwrap();
            if expects == "both" {
                // The first frame may come before the reply.
                let other: Response = read_frame(&mut wire.reader).unwrap();
                assert!(
                    matches!(
                        (&subscribed, &other),
                        (Response::Ok, Response::Event(Event::Preview { .. }))
                            | (Response::Event(Event::Preview { .. }), Response::Ok)
                    ),
                    "{subscribed:?}, {other:?}"
                );
                let frame = wire.call(Request::GetFrame { device: id() });
                assert!(matches!(frame, Response::Frame(_)), "{frame:?}");
            } else {
                let refused =
                    Response::Error("only Lampkey's window gets frames and keys".to_owned());
                assert_eq!(subscribed, refused);
                wire.send(&Request::GetFrame { device: id() });
                assert_eq!(
                    read_frame::<_, Response>(&mut wire.reader).unwrap(),
                    refused
                );
                // Nor what its keys are set to.
                wire.send(&Request::ShowLabels { device: id() });
                assert_eq!(
                    read_frame::<_, Response>(&mut wire.reader).unwrap(),
                    refused
                );
                // Everything else stays open to it, and still no event follows.
                wire.send(&Request::SetStaticColor {
                    device: id(),
                    color: Rgb::WHITE,
                });
                for _ in 0..3 {
                    assert!(
                        !read_frame::<_, Response>(&mut wire.reader)
                            .unwrap()
                            .is_event()
                    );
                    wire.send(&Request::ListDevices);
                }
            }
        }

        fn run_client_process(program: &std::path::Path, rig: &Rig, expects: &str) {
            let (_, module) = module_path!().split_once("::").unwrap();
            let output = std::process::Command::new(program)
                .args(["--exact", &format!("{module}::client_process"), "--ignored"])
                .env(CLIENT_PIPE, &rig.label)
                .env(CLIENT_EXPECTS, expects)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && said.contains("1 passed"),
                "{said}"
            );
        }

        /// The window is a second process of the daemon's executable.
        #[test]
        fn another_process_of_this_program_gets_frames_and_keys() {
            let rig = Rig::new(true);
            rig.usb(true);
            run_client_process(&std::env::current_exe().unwrap(), &rig, "both");
            assert_eq!(rig.host.input.lock().unwrap().first(), Some(&true));
        }

        #[cfg(not(feature = "smoke-clients"))]
        #[test]
        fn another_program_gets_neither_and_keys_are_not_read() {
            let rig = Rig::new(true);
            rig.usb(true);
            // The same code under another path is another program.
            let dir = tempfile::tempdir().unwrap();
            let other = dir.path().join("other.exe");
            std::fs::copy(std::env::current_exe().unwrap(), &other).unwrap();
            run_client_process(&other, &rig, "neither");
            assert!(rig.host.input.lock().unwrap().is_empty());
        }

        #[test]
        fn every_request_round_trips() {
            let rig = Rig::new(true);
            let mut wire = rig.connect();
            wire.hello();
            assert_eq!(wire.call(Request::Subscribe(Topic::Devices)), Response::Ok);
            rig.usb(true);
            let Response::Devices(list) = wire.call(Request::ListDevices) else {
                panic!("expected devices")
            };
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].status, DeviceStatus::LayoutGuessed);

            let Response::Layout(layout) = wire.call(Request::GetLayout {
                device: id(),
                layout_id: None,
            }) else {
                panic!("expected a layout")
            };
            assert_eq!(layout.id, "ansi");

            let red = Rgb::new(255, 0, 0);
            assert_eq!(
                wire.call(Request::SetStaticColor {
                    device: id(),
                    color: red
                }),
                Response::Ok
            );
            let keys = BTreeMap::from([(KeyId::Space, Rgb::WHITE)]);
            assert_eq!(
                wire.call(Request::SetKeyColors { device: id(), keys }),
                Response::Ok
            );
            let mut frame = Frame::filled(4, Rgb::BLACK);
            frame.as_mut_slice()[0] = red;
            assert_eq!(
                wire.call(Request::SetFrame {
                    device: id(),
                    frame: frame.clone()
                }),
                Response::Ok
            );
            assert_eq!(
                wire.call(Request::GetFrame { device: id() }),
                Response::Frame(frame)
            );
            assert_eq!(
                rig.fake.last_write("A").unwrap().colors,
                [red, Rgb::BLACK, Rgb::BLACK, Rgb::BLACK]
            );

            assert_eq!(
                wire.call(Request::SetLayoutOverride {
                    device: id(),
                    layout_id: Some("iso".into())
                }),
                Response::Ok
            );
            assert!(matches!(
                wire.call(Request::StartLayoutCheck { device: id() }),
                Response::LayoutCheck(LayoutCheckState::Step { step: 1, .. })
            ));
            assert!(matches!(
                wire.call(Request::LayoutCheckAnswer {
                    device: id(),
                    pressed: Some(KeyId::IntlBackslash)
                }),
                Response::LayoutCheck(LayoutCheckState::Done { .. })
            ));
            assert!(matches!(
                wire.call(Request::StartLayoutCheck { device: id() }),
                Response::LayoutCheck(LayoutCheckState::Step { .. })
            ));
            assert_eq!(
                wire.call(Request::CancelLayoutCheck { device: id() }),
                Response::Ok
            );
            assert_eq!(
                wire.call(Request::Unsubscribe(Topic::Devices)),
                Response::Ok
            );
            assert_eq!(wire.call(Request::OpenGui), Response::Ok);
            assert_eq!(rig.opened.0.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn subscribers_are_pushed_plug_and_unplug() {
            let rig = Rig::new(true);
            let mut wire = rig.connect();
            wire.hello();
            wire.call(Request::Subscribe(Topic::Devices));
            rig.usb(true);
            let Event::DeviceChanged(entry) = wire.next_event() else {
                panic!("expected a change")
            };
            assert_eq!(
                (entry.id.clone(), entry.status),
                (id(), DeviceStatus::LayoutGuessed)
            );
            rig.usb(false);
            let Event::DeviceChanged(entry) = wire.next_event() else {
                panic!("expected a change")
            };
            assert_eq!(entry.status, DeviceStatus::Disconnected);
        }

        #[test]
        fn a_board_without_its_sdk_is_pushed_and_then_removed() {
            let rig = Rig::new(false);
            let mut wire = rig.connect();
            wire.hello();
            wire.call(Request::Subscribe(Topic::Devices));
            rig.usb(true);
            let Event::DeviceChanged(entry) = wire.next_event() else {
                panic!("expected a change")
            };
            assert_eq!(entry.status, DeviceStatus::SdkMissing);
            rig.usb(false);
            assert_eq!(wire.next_event(), Event::DeviceRemoved(entry.id));
        }

        #[test]
        fn a_client_that_never_reads_does_not_stall_the_engine() {
            let rig = Rig::new(true);
            let mut stuck = rig.connect();
            stuck.hello();
            stuck.call(Request::Subscribe(Topic::Devices));
            // Replies pile up unread behind this client until its queue is full; then its reader thread waits, the
            // pipe fills and this sender blocks with it, so it floods from a thread of its own. The thread is left
            // blocked: only the engine and the other client are under test.
            thread::spawn(move || {
                for _ in 0..500 {
                    stuck.send(&Request::ListDevices);
                }
            });
            let mut live = rig.connect();
            live.hello();
            live.call(Request::Subscribe(Topic::Devices));
            for _ in 0..20 {
                rig.usb(true);
                assert!(
                    matches!(live.next_event(), Event::DeviceChanged(e) if e.status == DeviceStatus::LayoutGuessed)
                );
                rig.usb(false);
                assert!(
                    matches!(live.next_event(), Event::DeviceChanged(e) if e.status == DeviceStatus::Disconnected)
                );
            }
        }

        #[test]
        fn a_closed_client_does_not_break_events_for_the_others() {
            let rig = Rig::new(true);
            let mut gone = rig.connect();
            gone.hello();
            gone.call(Request::Subscribe(Topic::Devices));
            drop(gone);
            let mut live = rig.connect();
            live.hello();
            live.call(Request::Subscribe(Topic::Devices));
            rig.usb(true);
            assert!(matches!(live.next_event(), Event::DeviceChanged(_)));
        }

        fn profile_of(reply: Response) -> led_core::Profile {
            match reply {
                Response::Profile(p) => p,
                other => panic!("expected a profile, got {other:?}"),
            }
        }

        #[test]
        fn every_profile_request_round_trips_with_its_events() {
            use led_core::profile_file::ProfileFile;
            use led_core::{EffectSpec, Layer, Settings, profile::ActiveProfile};

            let rig = Rig::new(true);
            rig.usb(true);
            let mut wire = rig.connect();
            wire.hello();
            // Events are read on a connection of their own: on wire a reply may overtake or follow them.
            let mut watcher = rig.connect();
            watcher.hello();
            assert_eq!(
                watcher.call(Request::Subscribe(Topic::Profiles)),
                Response::Ok
            );

            let Response::Profiles(list) = wire.call(Request::ListProfiles) else {
                panic!("expected profiles")
            };
            assert_eq!(list.profiles.len(), 1);
            let default = list.active.id.clone();

            let new = led_core::Profile::new(led_core::ProfileId::new("new").unwrap(), "Two");
            let json = ProfileFile::from_profile(&new).to_json().unwrap();
            let made = profile_of(wire.call(Request::ImportProfile { json }));
            assert_eq!(watcher.next_event(), Event::ProfilesChanged);
            assert_eq!(
                profile_of(wire.call(Request::GetProfile {
                    id: made.id.clone()
                })),
                made
            );
            let mut three = made.clone();
            three.name = "Three".into();
            let json = ProfileFile::from_profile(&three).to_json().unwrap();
            let imported = profile_of(wire.call(Request::ImportProfile { json }));
            assert_eq!(imported.name, "Three");
            assert_eq!(
                wire.call(Request::RenameProfile {
                    id: imported.id.clone(),
                    name: "Four".into()
                }),
                Response::Ok
            );

            // A draft: previewed, saved, then switched to.
            let red = Rgb::new(255, 0, 0);
            let mut edited = made.clone();
            edited.layers = vec![Layer::new(EffectSpec::solid(red))];
            assert_eq!(
                wire.call(Request::SaveProfile(edited.clone())),
                Response::Ok
            );
            assert_eq!(
                wire.call(Request::SetActiveProfile {
                    id: made.id.clone()
                }),
                Response::Ok
            );
            assert_eq!(rig.fake.last_write("A").unwrap().colors, vec![red; 4]);
            let active = |id: &led_core::ProfileId, unsaved: bool| {
                Event::ActiveProfile(ActiveProfile {
                    id: id.clone(),
                    unsaved,
                })
            };
            assert_eq!(watcher.next_active(), active(&made.id, false));
            let mut draft = edited.clone();
            draft.brightness = 0.5;
            assert_eq!(wire.call(Request::PreviewProfile(draft)), Response::Ok);
            assert_eq!(watcher.next_active(), active(&made.id, true));
            assert_eq!(profile_of(wire.call(Request::RevertProfile)), edited);
            assert_eq!(watcher.next_active(), active(&made.id, false));
            assert_eq!(
                wire.call(Request::SetActiveProfile {
                    id: default.clone()
                }),
                Response::Ok
            );
            assert_eq!(watcher.next_active(), active(&default, false));
            assert_eq!(
                wire.call(Request::DeleteProfile { id: made.id }),
                Response::Ok
            );

            assert_eq!(
                wire.call(Request::GetSettings),
                Response::Settings(Settings::default())
            );
            let settings = Settings {
                fps_cap: 60,
                ..Settings::default()
            };
            assert_eq!(
                wire.call(Request::SetSettings(settings.clone())),
                Response::Ok
            );
            assert_eq!(
                wire.call(Request::GetSettings),
                Response::Settings(settings)
            );
            assert!(matches!(
                wire.call(Request::GetProfile { id: imported.id }),
                Response::Profile(_)
            ));
        }

        #[test]
        fn a_draft_ends_when_its_connection_drops() {
            let rig = Rig::new(true);
            rig.usb(true);
            let mut editor = rig.connect();
            editor.hello();
            let mut watcher = rig.connect();
            watcher.hello();
            watcher.call(Request::Subscribe(Topic::Profiles));

            let red = Rgb::new(255, 0, 0);
            assert_eq!(
                editor.call(Request::SetStaticColor {
                    device: id(),
                    color: red
                }),
                Response::Ok
            );
            assert!(matches!(
                watcher.next_event(),
                Event::ActiveProfile(a) if a.unsaved
            ));
            assert_eq!(rig.fake.last_write("A").unwrap().colors, vec![red; 4]);

            drop(editor);
            assert!(matches!(
                watcher.next_event(),
                Event::ActiveProfile(a) if !a.unsaved
            ));
            assert_ne!(rig.fake.last_write("A").unwrap().colors, vec![red; 4]);
        }
    }

    #[test]
    fn garbage_request_ends_the_connection_with_an_error() {
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.push(b'x');
        let opener = CountingOpener(Cell::new(0), false);
        let client = Client::new();
        assert!(matches!(
            handle_client(&mut Cursor::new(bytes), &client, true, &opener, &engine()),
            Err(IpcError::Json(_))
        ));
    }
}
