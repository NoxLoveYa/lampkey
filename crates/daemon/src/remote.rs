//! Second launch: ask the daemon that already runs to open the GUI.

use std::{error::Error, io, sync::mpsc, thread, time::Duration};

use led_core::{
    APP_VERSION,
    ipc::{IpcError, Request, Response, handshake, read_frame, write_frame},
};
use platform::{ipc, window};

/// The first daemon holds the instance lock a moment before its pipe exists, so `NotFound` is retried briefly.
const CONNECT_TRIES: u32 = 50;
const CONNECT_PAUSE: Duration = Duration::from_millis(100);
/// Longest wait for the whole exchange with the daemon.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn open_gui_in_running_daemon() -> Result<(), Box<dyn Error>> {
    within(EXCHANGE_TIMEOUT, exchange).map_err(Into::into)
}

fn exchange() -> Result<(), String> {
    let mut stream =
        connect_with(ipc::connect, CONNECT_TRIES, CONNECT_PAUSE).map_err(|e| unreachable(&e))?;
    let daemon = handshake(&mut stream, APP_VERSION).map_err(|e| e.to_string())?;
    if !daemon.is_compatible(APP_VERSION) {
        return Err(format!(
            "the running Lampkey is version {} (protocol {}); quit it from the tray and start again",
            daemon.app_version, daemon.protocol
        ));
    }
    // This process was just launched by the user and holds the right to take the foreground; pass it on.
    window::allow_any_foreground();
    write_frame(&mut stream, &Request::OpenGui).map_err(|e| e.to_string())?;
    match read_frame(&mut stream) {
        Ok(Response::Ok) => Ok(()),
        Ok(Response::Error(message)) => Err(message),
        Ok(other) => Err(IpcError::Unexpected(Box::new(other)).to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// No pipe at all, though the lock is taken: the installer holds it while it replaces or removes the files.
fn unreachable(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        "Lampkey is not answering. If it is being installed or removed, wait until that is done, then start it again."
            .into()
    } else {
        format!("cannot reach the running Lampkey: {error}")
    }
}

/// Runs `work` on its own thread and waits at most `timeout` for it. Pipe reads can not time out, so a daemon
/// that never answers is abandoned: the thread ends with the process, which exits right after.
fn within<T: Send + 'static>(
    timeout: Duration,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("lampkey-remote".into())
        .spawn(move || {
            let _ = tx.send(work()); // the receiver is gone after a timeout
        })
        .map_err(|e| e.to_string())?;
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(format!(
            "the running Lampkey did not answer within {} s",
            timeout.as_secs()
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err("the connection thread ended unexpectedly".into())
        }
    }
}

fn connect_with<S>(
    mut connect: impl FnMut() -> io::Result<S>,
    max_retries: u32,
    pause: Duration,
) -> io::Result<S> {
    let mut retries = 0;
    loop {
        match connect() {
            Err(e) if e.kind() == io::ErrorKind::NotFound && retries < max_retries => {
                retries += 1;
                thread::sleep(pause);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn not_found() -> io::Error {
        io::ErrorKind::NotFound.into()
    }

    #[test]
    fn connect_retries_not_found_until_the_pipe_exists() {
        let mut calls = 0;
        let got = connect_with(
            || {
                calls += 1;
                if calls < 4 {
                    Err(not_found())
                } else {
                    Ok(calls)
                }
            },
            10,
            Duration::ZERO,
        );
        assert_eq!(got.unwrap(), 4);
    }

    #[test]
    fn connect_gives_up_after_the_retries() {
        let mut calls = 0;
        let got = connect_with(
            || {
                calls += 1;
                Err::<(), _>(not_found())
            },
            3,
            Duration::ZERO,
        );
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(calls, 4, "first try plus 3 retries");
    }

    #[test]
    fn connect_does_not_retry_other_errors() {
        let mut calls = 0;
        let got = connect_with(
            || {
                calls += 1;
                Err::<(), _>(io::ErrorKind::PermissionDenied.into())
            },
            10,
            Duration::ZERO,
        );
        assert_eq!(got.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_daemon_that_never_answers_times_out() {
        // The worker waits on a channel nobody sends to, standing in for a read that never returns.
        let (_keep_open, never) = mpsc::channel::<()>();
        let got = within(Duration::from_millis(200), move || {
            let _ = never.recv();
            Ok(())
        });
        assert!(got.unwrap_err().contains("did not answer"));
    }

    #[test]
    fn an_answer_in_time_passes_through() {
        assert_eq!(within(Duration::from_secs(30), || Ok(7)), Ok(7));
        assert_eq!(
            within(Duration::from_secs(30), || Err::<(), _>("no".into())),
            Err("no".to_owned())
        );
    }
}
