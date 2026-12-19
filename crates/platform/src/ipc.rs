//! Byte stream between daemon and GUI: a per-user named pipe on Windows whose DACL admits only the current user
//! (the default pipe DACL lets Everyone read). Clients check that the server runs as the current user.

use std::io;

#[cfg(windows)]
mod pipe;

#[cfg(windows)]
pub use pipe::{IpcListener, IpcStream};

/// Daemon side: bind once, then accept clients. `PermissionDenied` means another process holds the pipe name.
#[cfg(windows)]
pub fn bind() -> io::Result<IpcListener> {
    let sid = crate::user_sid::current()?;
    pipe::bind_at(&pipe::pipe_name(&sid)?, &sid)
}

/// GUI or second-launch side. `NotFound` means no daemon is listening; `PermissionDenied` means the pipe is
/// served by a process of another user.
#[cfg(windows)]
pub fn connect() -> io::Result<IpcStream> {
    let sid = crate::user_sid::current()?;
    pipe::connect_at(&pipe::pipe_name(&sid)?, &sid)
}

#[cfg(not(windows))]
pub use unsupported::{IpcListener, IpcStream};

#[cfg(not(windows))]
pub fn bind() -> io::Result<IpcListener> {
    crate::unsupported()
}

#[cfg(not(windows))]
pub fn connect() -> io::Result<IpcStream> {
    crate::unsupported()
}

#[cfg(not(windows))]
mod unsupported {
    use std::io::{self, Read, Write};

    pub struct IpcStream;
    pub struct IpcListener;

    impl IpcListener {
        pub fn accept(&self) -> io::Result<IpcStream> {
            crate::unsupported()
        }
    }

    impl Read for IpcStream {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            crate::unsupported()
        }
    }

    impl Write for IpcStream {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            crate::unsupported()
        }
        fn flush(&mut self) -> io::Result<()> {
            crate::unsupported()
        }
    }
}
