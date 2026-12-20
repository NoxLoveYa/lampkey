//! IPC server: one thread per client, requests answered in order.

use std::{
    io::{self, Read, Write},
    sync::Arc,
    thread,
    time::Duration,
};

use led_core::{
    APP_VERSION,
    ipc::{IpcError, PROTOCOL, Request, Response, read_frame, write_frame},
};
use platform::ipc::IpcListener;

use crate::gui_launcher::OpenGui;

/// Pause after a failed `accept`; it doubles with every failure in a row.
const ACCEPT_BACKOFF_START: Duration = Duration::from_secs(1);
const ACCEPT_BACKOFF_MAX: Duration = Duration::from_secs(60);
/// Longest client `app_version` that reaches the log.
const LOGGED_VERSION_CHARS: usize = 64;

fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(ACCEPT_BACKOFF_MAX)
}

pub fn serve(listener: IpcListener, opener: Arc<impl OpenGui + Send + Sync + 'static>) {
    let mut failures = 0u32;
    let mut backoff = ACCEPT_BACKOFF_START;
    loop {
        match listener.accept() {
            Ok(mut stream) => {
                if failures > 0 {
                    log::info!("ipc accept works again after {failures} failures");
                    failures = 0;
                    backoff = ACCEPT_BACKOFF_START;
                }
                let opener = Arc::clone(&opener);
                let spawned = thread::Builder::new()
                    .name("led-setter-ipc-client".into())
                    .spawn(move || match handle_client(&mut stream, opener.as_ref()) {
                        Ok(()) => log::debug!("ipc client left"),
                        Err(e) => log::warn!("ipc client dropped: {e}"),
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

/// Answers requests until the client closes the pipe.
fn handle_client<S: Read + Write>(stream: &mut S, opener: &impl OpenGui) -> Result<(), IpcError> {
    let mut greeted = false;
    loop {
        let request = match read_frame(stream) {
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
        write_frame(stream, &answer(request, opener, &mut greeted))?;
    }
}

/// Text of an untrusted string that is safe to log: quoted, escaped and cut short.
fn loggable(text: &str) -> String {
    format!(
        "{:?}",
        text.chars().take(LOGGED_VERSION_CHARS).collect::<String>()
    )
}

/// `greeted` turns true at the first `Hello`; every other request before it is refused.
fn answer(request: Request, opener: &impl OpenGui, greeted: &mut bool) -> Response {
    if !*greeted && !matches!(request, Request::Hello { .. }) {
        return Response::Error("send Hello first".into());
    }
    match request {
        Request::Hello {
            protocol,
            app_version,
        } => {
            *greeted = true;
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
        // The M1 device messages are served by the engine once it exists.
        _ => Response::Error("not supported yet".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, io::Cursor};

    use super::*;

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

    /// Feeds requests in, collects the replies.
    struct Fake {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.output.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn run(requests: &[Request], opener: &CountingOpener) -> (Vec<Response>, Result<(), IpcError>) {
        let mut input = Vec::new();
        for r in requests {
            write_frame(&mut input, r).unwrap();
        }
        let mut s = Fake {
            input: Cursor::new(input),
            output: Vec::new(),
        };
        let result = handle_client(&mut s, opener);
        let mut out = Cursor::new(s.output);
        let mut replies = Vec::new();
        while let Ok(r) = read_frame::<_, Response>(&mut out) {
            replies.push(r);
        }
        (replies, result)
    }

    #[test]
    fn hello_then_open_gui() {
        let opener = CountingOpener(Cell::new(0), false);
        let hello = Request::Hello {
            protocol: PROTOCOL,
            app_version: APP_VERSION.into(),
        };
        let (replies, result) = run(&[hello, Request::OpenGui], &opener);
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

    #[test]
    fn hello_with_other_version_still_gets_our_versions() {
        let opener = CountingOpener(Cell::new(0), false);
        let hello = Request::Hello {
            protocol: PROTOCOL + 1,
            app_version: "0.0.0-other".into(),
        };
        let (replies, _) = run(&[hello], &opener);
        assert_eq!(
            replies,
            [Response::Hello {
                protocol: PROTOCOL,
                app_version: APP_VERSION.into()
            }]
        );
    }

    #[test]
    fn open_failure_is_reported_not_fatal() {
        let opener = CountingOpener(Cell::new(0), true);
        let hello = Request::Hello {
            protocol: PROTOCOL,
            app_version: APP_VERSION.into(),
        };
        let (replies, result) = run(&[hello, Request::OpenGui], &opener);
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
            &[
                Request::ListDevices,
                Request::Subscribe(led_core::device::Topic::Devices),
            ],
            &opener,
        );
        assert!(result.is_ok());
        assert!(
            matches!(&replies[..], [Response::Error(a), Response::Error(b)] if a.contains("Hello") && b.contains("Hello"))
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

    #[test]
    fn garbage_request_ends_the_connection_with_an_error() {
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.push(b'x');
        let mut s = Fake {
            input: Cursor::new(bytes),
            output: Vec::new(),
        };
        let opener = CountingOpener(Cell::new(0), false);
        assert!(matches!(
            handle_client(&mut s, &opener),
            Err(IpcError::Json(_))
        ));
    }
}
