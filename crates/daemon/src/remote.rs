//! Second launch: ask the daemon that already runs to open the GUI.

use std::{error::Error, io, thread, time::Duration};

use led_core::{
    APP_VERSION,
    ipc::{IpcError, Request, Response, handshake, read_frame, write_frame},
};
use platform::ipc;

/// The first daemon holds the instance lock a moment before its pipe exists, so `NotFound` is retried briefly.
const CONNECT_TRIES: u32 = 50;
const CONNECT_PAUSE: Duration = Duration::from_millis(100);

pub fn open_gui_in_running_daemon() -> Result<(), Box<dyn Error>> {
    let mut stream = connect()?;
    let daemon = handshake(&mut stream, APP_VERSION)?;
    if !daemon.is_compatible(APP_VERSION) {
        return Err(format!(
            "the running led-setter is version {} (protocol {}); quit it from the tray and start again",
            daemon.app_version, daemon.protocol
        )
        .into());
    }
    write_frame(&mut stream, &Request::OpenGui)?;
    match read_frame(&mut stream)? {
        Response::Ok => Ok(()),
        Response::Error(message) => Err(message.into()),
        other => Err(IpcError::Unexpected(other).into()),
    }
}

fn connect() -> io::Result<ipc::IpcStream> {
    let mut tries = 0;
    loop {
        match ipc::connect() {
            Err(e) if e.kind() == io::ErrorKind::NotFound && tries < CONNECT_TRIES => {
                tries += 1;
                thread::sleep(CONNECT_PAUSE);
            }
            result => return result,
        }
    }
}
