//! Overlapped transfers on an open interface: the event that says one is over, and a port whose transfers are each
//! cancelled when they take too long.

use std::{
    cell::RefCell,
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
    rc::Rc,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, HANDLE, WAIT_OBJECT_0},
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, WaitForSingleObject},
    },
};

pub fn event() -> io::Result<OwnedHandle> {
    // SAFETY: a manual-reset, unsignalled, unnamed event with default security.
    let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// How long a cancelled transfer is given to end.
const CANCEL: Duration = Duration::from_millis(500);

/// One overlapped transfer. Windows writes into `overlapped` and `buffer` until it is over: both are held by raw
/// pointers, so that no reference to them is made before then, and are freed by [`Transfer::end`] alone. Dropped
/// without it, they stay.
pub struct Transfer {
    overlapped: *mut OVERLAPPED,
    buffer: *mut [u8],
    /// Signalled when the transfer is over.
    pub ready: OwnedHandle,
    file: Rc<OwnedHandle>,
}

impl Transfer {
    fn new(buffer: Vec<u8>, file: &Rc<OwnedHandle>) -> io::Result<Self> {
        let ready = event()?;
        // SAFETY: OVERLAPPED is plain data; zero is a valid value.
        let mut overlapped: OVERLAPPED = unsafe { mem::zeroed() };
        overlapped.hEvent = ready.as_raw_handle();
        Ok(Self {
            overlapped: Box::into_raw(Box::new(overlapped)),
            buffer: Box::into_raw(buffer.into_boxed_slice()),
            ready,
            file: Rc::clone(file),
        })
    }

    /// Frees what Windows was given, and gives the buffer back.
    ///
    /// # Safety
    ///
    /// The transfer is over, or was never begun.
    pub unsafe fn end(self) -> Vec<u8> {
        // SAFETY: both came from `Box::into_raw` in `new`, Windows has let go of them, and `self` goes with them.
        unsafe {
            drop(Box::from_raw(self.overlapped));
            Box::from_raw(self.buffer).into_vec()
        }
    }
}

/// Whether the event `ready` is signalled within `limit`: its transfer is over then.
pub fn signalled_within(ready: HANDLE, limit: Duration) -> bool {
    let ms = limit.as_nanos().div_ceil(1_000_000).min(60_000) as u32;
    // SAFETY: an open event handle.
    unsafe { WaitForSingleObject(ready, ms) == WAIT_OBJECT_0 }
}

/// The error of a port with a transfer that did not end. A timeout: an answer may still come.
fn held_on() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        "a keyboard does not let go of a transfer",
    )
}

/// The transfers that did not end when they were cancelled, with their paths. Each is kept until it has ended, and no
/// path with one is opened again.
pub type Stuck = Rc<RefCell<Vec<(String, Transfer)>>>;

pub struct Port {
    pub path: String,
    pub file: Rc<OwnedHandle>,
    pub input: usize,
    pub opened: Instant,
    pub stuck: Stuck,
    /// A transfer of this port did not end: it does nothing more.
    pub dead: bool,
    /// [`signalled_within`], or a test's stand-in for a Windows that holds on to a transfer.
    pub wait: fn(HANDLE, Duration) -> bool,
}

impl Port {
    /// Runs the transfer that `start` begins on `buffer`, given by its address and length. The buffer and the bytes
    /// moved, or `None` when it did not end within `limit` and was cancelled. An error, and no transfer any more, once
    /// one does not even end then.
    pub fn transfer(
        &mut self,
        buffer: Vec<u8>,
        limit: Duration,
        start: impl FnOnce(HANDLE, *mut u8, u32, *mut OVERLAPPED) -> i32,
    ) -> io::Result<Option<(Vec<u8>, usize)>> {
        if self.dead {
            return Err(held_on());
        }
        let len = buffer.len() as u32;
        let transfer = Transfer::new(buffer, &self.file)?;
        let file = transfer.file.as_raw_handle();
        let ready = transfer.ready.as_raw_handle();
        if start(file, transfer.buffer.cast(), len, transfer.overlapped) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                // SAFETY: it was never begun.
                drop(unsafe { transfer.end() });
                return Err(error);
            }
        }
        if !(self.wait)(ready, limit) {
            // SAFETY: an open handle and the OVERLAPPED of its transfer.
            unsafe { CancelIoEx(file, transfer.overlapped) };
            if !(self.wait)(ready, CANCEL) {
                log::warn!("a keyboard does not let go of a transfer");
                self.dead = true;
                self.stuck.borrow_mut().push((self.path.clone(), transfer));
                return Err(held_on());
            }
        }
        let mut moved = 0;
        // SAFETY: the transfer is over.
        let ended = match unsafe { GetOverlappedResult(file, transfer.overlapped, &mut moved, 0) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        };
        // SAFETY: the transfer is over.
        let buffer = unsafe { transfer.end() };
        match ended {
            Ok(()) => Ok(Some((buffer, moved as usize))),
            Err(e) if e.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
