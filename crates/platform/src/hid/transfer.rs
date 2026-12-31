//! Overlapped transfers on an open interface: the event that says one is over, and a port whose transfers are each
//! cancelled when they take too long.

use std::{
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::Duration,
};

use widestring::U16CString;
use windows_sys::Win32::{
    Foundation::{
        ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
        WAIT_OBJECT_0,
    },
    Storage::FileSystem::FILE_FLAG_OVERLAPPED,
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, WaitForSingleObject},
        WindowsProgramming::QueryUnbiasedInterruptTime,
    },
};

use super::interface::create_file;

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
    file: Arc<OwnedHandle>,
}

// SAFETY: the pointers are the transfer's own, and nothing about an overlapped transfer is bound to the thread that
// began it: `GetOverlappedResult` may be asked, and the memory freed, on any thread.
unsafe impl Send for Transfer {}

impl Transfer {
    fn new(buffer: Vec<u8>, file: &Arc<OwnedHandle>) -> io::Result<Self> {
        let ready = event()?;
        // SAFETY: OVERLAPPED is plain data; zero is a valid value.
        let mut overlapped: OVERLAPPED = unsafe { mem::zeroed() };
        overlapped.hEvent = ready.as_raw_handle();
        Ok(Self {
            overlapped: Box::into_raw(Box::new(overlapped)),
            buffer: Box::into_raw(buffer.into_boxed_slice()),
            ready,
            file: Arc::clone(file),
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

/// How long this PC has been awake since it started. `Instant` goes on while it sleeps: a transfer that a system sleep
/// cut in two would count as hours late, and its board as one that hangs.
pub fn awake() -> Duration {
    let mut hundreds_of_ns = 0;
    // SAFETY: writes one number.
    unsafe { QueryUnbiasedInterruptTime(&mut hundreds_of_ns) };
    Duration::from_nanos(hundreds_of_ns * 100)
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

type List = Arc<Mutex<Vec<(String, Transfer)>>>;

/// The transfers that did not end when they were cancelled, with their paths. Each is kept until it has ended, and no
/// path with one is opened again. The default is the one list of the process.
#[derive(Clone)]
pub struct Stuck(List);

impl Default for Stuck {
    fn default() -> Self {
        static PROCESS: LazyLock<List> = LazyLock::new(List::default);
        Self(Arc::clone(&PROCESS))
    }
}

impl Stuck {
    fn keep(&self, path: String, transfer: Transfer) {
        let mut stuck = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        stuck.push((path, transfer));
    }

    /// Frees the transfers that have ended by now. Whether `path` still has one.
    fn holds(&self, path: &str) -> bool {
        let mut stuck = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for at in (0..stuck.len()).rev() {
            if signalled_within(stuck[at].1.ready.as_raw_handle(), Duration::ZERO) {
                let (_, transfer) = stuck.swap_remove(at);
                // SAFETY: its event says that the transfer is over.
                drop(unsafe { transfer.end() });
            }
        }
        stuck.iter().any(|(p, _)| p.eq_ignore_ascii_case(path))
    }
}

pub struct Port {
    pub path: String,
    pub file: Arc<OwnedHandle>,
    pub input: usize,
    pub stuck: Stuck,
    /// A transfer of this port did not end: it does nothing more.
    pub dead: bool,
    /// A transfer of this port was not over within its limit, whatever became of it when it was cancelled.
    pub late: bool,
    /// [`signalled_within`], or a test's stand-in for a Windows that holds on to a transfer.
    pub wait: fn(HANDLE, Duration) -> bool,
}

/// Opens the interface at `path` for reports both ways, shared with other programs, its input reports `input` long at
/// most. Not while an earlier transfer on it has not ended.
pub fn open_port(path: &str, input: usize, stuck: Stuck) -> io::Result<Port> {
    if stuck.holds(path) {
        return Err(io::Error::other("an earlier transfer has not ended"));
    }
    let wide = U16CString::from_str(path).map_err(io::Error::other)?;
    let access = GENERIC_READ | GENERIC_WRITE;
    let file = create_file(&wide, access, FILE_FLAG_OVERLAPPED)?;
    Ok(Port::new(path.to_owned(), file, input, stuck))
}

impl Port {
    /// The port over `file`, open for overlapped transfers.
    pub fn new(path: String, file: OwnedHandle, input: usize, stuck: Stuck) -> Self {
        Self {
            path,
            file: Arc::new(file),
            input,
            stuck,
            dead: false,
            late: false,
            wait: signalled_within,
        }
    }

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
            self.late = true;
            // SAFETY: an open handle and the OVERLAPPED of its transfer.
            unsafe { CancelIoEx(file, transfer.overlapped) };
            if !(self.wait)(ready, CANCEL) {
                log::warn!("a keyboard does not let go of a transfer");
                self.dead = true;
                self.stuck.keep(self.path.clone(), transfer);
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

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::SetEvent;

    use super::*;

    #[test]
    fn a_path_with_a_transfer_that_has_not_ended_is_held_until_it_has() {
        let stuck = Stuck(List::default());
        // Never begun: its event stays unsignalled until the test sets it, as for a transfer Windows holds on to.
        let file = Arc::new(event().unwrap());
        let transfer = Transfer::new(vec![0; 8], &file).unwrap();
        let ended = transfer.ready.as_raw_handle();
        stuck.keep(r"\\?\hid#board".into(), transfer);
        assert!(stuck.holds(r"\\?\HID#Board"));
        assert!(!stuck.holds(r"\\?\hid#other"));
        let refused = open_port(r"\\?\hid#board", 8, stuck.clone()).err().unwrap();
        assert_eq!(refused.to_string(), "an earlier transfer has not ended");
        // SAFETY: the event of the transfer, which the list still holds.
        unsafe { SetEvent(ended) };
        assert!(!stuck.holds(r"\\?\hid#board"));
    }
}
