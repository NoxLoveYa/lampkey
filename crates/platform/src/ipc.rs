//! Byte stream between daemon and GUI: a per-user named pipe on Windows whose DACL admits only the current user
//! (the default pipe DACL lets Everyone read). Clients check that the server runs as the current user.

use std::io;

#[cfg(windows)]
mod peer;
#[cfg(windows)]
mod pipe;

#[cfg(windows)]
pub use peer::peer_is_this_program;
#[cfg(windows)]
pub use pipe::{IpcHalf, IpcListener, IpcStream, split};

/// Daemon side: bind once, then accept clients. `PermissionDenied` means another process holds the pipe name.
#[cfg(windows)]
pub fn bind() -> io::Result<IpcListener> {
    bind_labeled(crate::instance::label().as_deref())
}

/// [`bind`] on the pipe of instance `label` (`None`: the default one). Tests use a label of their own.
#[cfg(windows)]
pub fn bind_labeled(label: Option<&str>) -> io::Result<IpcListener> {
    let sid = crate::user_sid::current()?;
    pipe::bind_at(&pipe::pipe_name(&sid, label)?, &sid)
}

/// GUI or second-launch side. `NotFound` means no daemon is listening; `PermissionDenied` means the pipe is
/// served by a process of another user.
#[cfg(windows)]
pub fn connect() -> io::Result<IpcStream> {
    connect_labeled(crate::instance::label().as_deref())
}

/// [`connect`] to the pipe of instance `label`.
#[cfg(windows)]
pub fn connect_labeled(label: Option<&str>) -> io::Result<IpcStream> {
    let sid = crate::user_sid::current()?;
    pipe::connect_at(&pipe::pipe_name(&sid, label)?, &sid)
}

#[cfg(not(windows))]
pub use unsupported::{IpcHalf, IpcListener, IpcStream, split};

#[cfg(not(windows))]
pub fn bind() -> io::Result<IpcListener> {
    crate::unsupported()
}

#[cfg(not(windows))]
pub fn bind_labeled(_: Option<&str>) -> io::Result<IpcListener> {
    crate::unsupported()
}

#[cfg(not(windows))]
pub fn connect() -> io::Result<IpcStream> {
    crate::unsupported()
}

#[cfg(not(windows))]
pub fn connect_labeled(_: Option<&str>) -> io::Result<IpcStream> {
    crate::unsupported()
}

#[cfg(not(windows))]
pub fn peer_is_this_program(_: &IpcStream) -> io::Result<bool> {
    crate::unsupported()
}

#[cfg(not(windows))]
mod unsupported {
    use std::io::{self, Read, Write};

    pub struct IpcStream;
    pub struct IpcHalf;
    pub struct IpcListener;

    pub fn split(_: IpcStream) -> (IpcHalf, IpcHalf) {
        (IpcHalf, IpcHalf)
    }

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

    impl Read for IpcHalf {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            crate::unsupported()
        }
    }

    impl Write for IpcHalf {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            crate::unsupported()
        }
        fn flush(&mut self) -> io::Result<()> {
            crate::unsupported()
        }
    }
}
