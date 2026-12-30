//! The vendor interfaces as Windows has them, all input and output overlapped, so that every wait has an end.

use std::{
    cell::RefCell,
    io, mem,
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr,
    rc::Rc,
    time::{Duration, Instant},
};

use widestring::U16CString;
use windows_sys::Win32::{
    Foundation::{
        ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
        WAIT_OBJECT_0,
    },
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile},
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
        Threading::WaitForSingleObject,
    },
};

use super::{ANSWER, Bus, Collection, Wire};
use crate::{
    system_events::{parse_hid_path, present_usb},
    vendor_keys::imp::{capabilities, create_file, event, present_hid},
};

/// `IOCTL_HID_SET_FEATURE` (`hidclass.h`: `HID_IN_CTL_CODE(100)`), which `windows-sys` does not have. `HidD_SetFeature`
/// is this without a time limit.
const IOCTL_HID_SET_FEATURE: u32 = 0x000B_0191;
/// `IOCTL_HID_FLUSH_QUEUE` (`hidclass.h`: `HID_CTL_CODE(101)`): `HidD_FlushQueue` is this without a time limit.
const IOCTL_HID_FLUSH_QUEUE: u32 = 0x000B_0197;

/// How long a cancelled transfer is given to end.
const CANCEL: Duration = Duration::from_millis(500);

/// One overlapped transfer. Windows writes into `overlapped` and `buffer` until it is over: both are held by raw
/// pointers, so that no reference to them is made before then, and are freed by [`Transfer::end`] alone. Dropped
/// without it, they stay.
struct Transfer {
    overlapped: *mut OVERLAPPED,
    buffer: *mut [u8],
    /// Signalled when the transfer is over.
    ready: OwnedHandle,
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
    unsafe fn end(self) -> Vec<u8> {
        // SAFETY: both came from `Box::into_raw` in `new`, Windows has let go of them, and `self` goes with them.
        unsafe {
            drop(Box::from_raw(self.overlapped));
            Box::from_raw(self.buffer).into_vec()
        }
    }
}

/// Whether the event `ready` is signalled within `limit`: its transfer is over then.
fn signalled_within(ready: HANDLE, limit: Duration) -> bool {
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
type Stuck = Rc<RefCell<Vec<(String, Transfer)>>>;

#[derive(Default)]
pub(super) struct Hid {
    stuck: Stuck,
}

impl Hid {
    /// The port over `file`, open for overlapped transfers, whose input reports are `input` long at most.
    fn port(&self, path: String, file: OwnedHandle, input: usize) -> Port {
        Port {
            path,
            file: Rc::new(file),
            input,
            opened: Instant::now(),
            stuck: Rc::clone(&self.stuck),
            dead: false,
            wait: signalled_within,
        }
    }
}

impl Bus for Hid {
    type Wire = Port;

    fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
        Ok(present_usb()?.iter().map(|u| (u.vid, u.pid)).collect())
    }

    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
        let mut out = Vec::new();
        for path in present_hid()? {
            let Some(usb) = parse_hid_path(&path)
                .map(|id| (id.vid, id.pid))
                .filter(|usb| ids.contains(usb))
            else {
                continue;
            };
            let wide = U16CString::from_str(&path).map_err(io::Error::other)?;
            match capabilities(&wide) {
                Ok(caps) => out.push(Collection {
                    path,
                    usb,
                    usage_page: caps.UsagePage,
                    usage: caps.Usage,
                    input_report: caps.InputReportByteLength,
                    feature_report: caps.FeatureReportByteLength,
                }),
                // It is not the one to ask, then: with that one unseen there is none, and nothing is sent.
                Err(e) => log::debug!("cannot ask what a HID collection is: {e}"),
            }
        }
        Ok(out)
    }

    fn open(&self, collection: &Collection) -> io::Result<Port> {
        let mut stuck = self.stuck.borrow_mut();
        for at in (0..stuck.len()).rev() {
            if signalled_within(stuck[at].1.ready.as_raw_handle(), Duration::ZERO) {
                let (_, transfer) = stuck.swap_remove(at);
                // SAFETY: its event says that the transfer is over.
                drop(unsafe { transfer.end() });
            }
        }
        if stuck.iter().any(|(p, _)| *p == collection.path) {
            return Err(io::Error::other("an earlier transfer has not ended"));
        }
        drop(stuck);
        let path = U16CString::from_str(&collection.path).map_err(io::Error::other)?;
        let access = GENERIC_READ | GENERIC_WRITE;
        let file = create_file(&path, access, FILE_FLAG_OVERLAPPED)?;
        let input = collection.input_report.into();
        Ok(self.port(collection.path.clone(), file, input))
    }
}

pub(super) struct Port {
    path: String,
    file: Rc<OwnedHandle>,
    input: usize,
    opened: Instant,
    stuck: Stuck,
    /// A transfer of this port did not end: it does nothing more.
    dead: bool,
    /// [`signalled_within`], or a test's stand-in for a Windows that holds on to a transfer.
    wait: fn(HANDLE, Duration) -> bool,
}

impl Port {
    /// Runs the transfer that `start` begins on `buffer`, given by its address and length. The buffer and the bytes
    /// moved, or `None` when it did not end within `limit` and was cancelled. An error, and no transfer any more, once
    /// one does not even end then.
    fn transfer(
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

impl Wire for Port {
    fn now(&self) -> Duration {
        self.opened.elapsed()
    }

    /// Empties the queue of this handle in Windows.
    fn drain(&mut self) -> io::Result<()> {
        let flushed = self.transfer(Vec::new(), ANSWER, |file, _, _, overlapped| {
            // SAFETY: no buffers; `overlapped` is kept until the transfer is over (`Transfer`).
            unsafe {
                DeviceIoControl(
                    file,
                    IOCTL_HID_FLUSH_QUEUE,
                    ptr::null(),
                    0,
                    ptr::null_mut(),
                    0,
                    ptr::null_mut(),
                    overlapped,
                )
            }
        })?;
        flushed
            .map(drop)
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }

    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        let sent = self.transfer(report.to_vec(), limit, |file, buffer, len, overlapped| {
            // SAFETY: the buffer and `overlapped` are kept until the transfer is over (`Transfer`).
            unsafe {
                DeviceIoControl(
                    file,
                    IOCTL_HID_SET_FEATURE,
                    buffer.cast_const().cast(),
                    len,
                    ptr::null_mut(),
                    0,
                    ptr::null_mut(),
                    overlapped,
                )
            }
        })?;
        sent.map(drop).ok_or_else(|| io::ErrorKind::TimedOut.into())
    }

    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
        let read = self.transfer(
            vec![0; self.input],
            limit,
            |file, buffer, len, overlapped| {
                // SAFETY: as above.
                unsafe { ReadFile(file, buffer, len, ptr::null_mut(), overlapped) }
            },
        )?;
        Ok(read.map(|(mut report, len)| {
            report.truncate(len);
            report
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::vendor_keys::imp::tests::pipe;

    #[test]
    fn a_port_whose_transfer_does_not_end_does_nothing_more() {
        let (mut device, client) = pipe();
        let mut port = Hid::default().port("pipe".into(), client, 2);
        // As when Windows holds on to the transfer, also once it is cancelled.
        port.wait = |_, _| false;
        let held = port.receive(Duration::ZERO).map_err(|e| e.kind());
        assert_eq!(held, Err(io::ErrorKind::TimedOut), "not a quiet read");
        port.wait = signalled_within;
        device.write_all(&[1, 2]).unwrap();
        let after = port.receive(Duration::from_secs(30));
        assert!(after.is_err(), "a report is there, and is not read");
    }
}
