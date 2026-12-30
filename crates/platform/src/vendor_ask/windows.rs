//! The vendor interfaces as Windows has them, all input and output overlapped, so that every wait has an end.

use std::{
    cell::RefCell,
    io,
    mem::{self, ManuallyDrop},
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr,
    rc::Rc,
    time::{Duration, Instant},
};

use widestring::U16CString;
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::HidD_FlushQueue,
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

use super::{Bus, Collection, Wire};
use crate::{
    system_events::{parse_hid_path, present_usb},
    vendor_keys::imp::{capabilities, create_file, event, present_hid},
};

/// `IOCTL_HID_SET_FEATURE` (`hidclass.h`: `HID_IN_CTL_CODE(100)`), which `windows-sys` does not have. `HidD_SetFeature`
/// is this without a time limit.
const IOCTL_HID_SET_FEATURE: u32 = 0x000B_0191;

/// How long a cancelled transfer is given to end.
const CANCEL: Duration = Duration::from_millis(500);

/// One overlapped transfer. Windows writes into it until it is over, so it must not move or go before that.
struct Transfer {
    overlapped: OVERLAPPED,
    buffer: Vec<u8>,
    ready: OwnedHandle,
    file: Rc<OwnedHandle>,
}

impl Transfer {
    /// Whether it is over within `limit`.
    fn over_within(&self, limit: Duration) -> bool {
        let ms = limit.as_nanos().div_ceil(1_000_000).min(60_000) as u32;
        // SAFETY: an open event handle.
        unsafe { WaitForSingleObject(self.ready.as_raw_handle(), ms) == WAIT_OBJECT_0 }
    }
}

/// The transfers that did not end when they were cancelled, with their paths. Each is kept until it has ended, and no
/// path with one is opened again.
type Stuck = Rc<RefCell<Vec<(String, ManuallyDrop<Box<Transfer>>)>>>;

#[derive(Default)]
pub(super) struct Hid {
    stuck: Stuck,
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
        self.stuck.borrow_mut().retain_mut(|(_, transfer)| {
            let over = transfer.over_within(Duration::ZERO);
            if over {
                // SAFETY: the transfer has ended, and this entry goes with it.
                unsafe { ManuallyDrop::drop(transfer) };
            }
            !over
        });
        if self
            .stuck
            .borrow()
            .iter()
            .any(|(p, _)| *p == collection.path)
        {
            return Err(io::Error::other("an earlier transfer has not ended"));
        }
        let path = U16CString::from_str(&collection.path).map_err(io::Error::other)?;
        let access = GENERIC_READ | GENERIC_WRITE;
        let file = create_file(&path, access, FILE_FLAG_OVERLAPPED)?;
        Ok(Port {
            path: collection.path.clone(),
            file: Rc::new(file),
            input: collection.input_report.into(),
            opened: Instant::now(),
            stuck: Rc::clone(&self.stuck),
        })
    }
}

pub(super) struct Port {
    path: String,
    file: Rc<OwnedHandle>,
    input: usize,
    opened: Instant,
    stuck: Stuck,
}

impl Port {
    /// Runs the transfer that `start` begins on `buffer`. The buffer and the bytes moved, or `None` when it did not end
    /// within `limit` and was cancelled.
    fn transfer(
        &self,
        buffer: Vec<u8>,
        limit: Duration,
        start: impl FnOnce(HANDLE, &mut [u8], *mut OVERLAPPED) -> i32,
    ) -> io::Result<Option<(Vec<u8>, usize)>> {
        let mut transfer = Box::new(Transfer {
            // SAFETY: OVERLAPPED is plain data; zero is a valid value.
            overlapped: unsafe { mem::zeroed() },
            buffer,
            ready: event()?,
            file: Rc::clone(&self.file),
        });
        transfer.overlapped.hEvent = transfer.ready.as_raw_handle();
        let file = transfer.file.as_raw_handle();
        let Transfer {
            overlapped, buffer, ..
        } = &mut *transfer;
        if start(file, buffer, overlapped) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(error);
            }
        }
        if !transfer.over_within(limit) {
            // SAFETY: an open handle and the OVERLAPPED of its transfer.
            unsafe { CancelIoEx(file, &transfer.overlapped) };
            if !transfer.over_within(CANCEL) {
                log::warn!("a keyboard does not let go of a transfer");
                let kept = (self.path.clone(), ManuallyDrop::new(transfer));
                self.stuck.borrow_mut().push(kept);
                return Ok(None);
            }
        }
        let mut moved = 0;
        // SAFETY: the transfer is over.
        if unsafe { GetOverlappedResult(file, &transfer.overlapped, &mut moved, 0) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) {
                return Ok(None);
            }
            return Err(error);
        }
        Ok(Some((mem::take(&mut transfer.buffer), moved as usize)))
    }
}

impl Wire for Port {
    fn now(&self) -> Duration {
        self.opened.elapsed()
    }

    fn drain(&mut self) -> io::Result<()> {
        // SAFETY: an open HID handle. This empties the queue of this handle in Windows.
        if unsafe { HidD_FlushQueue(self.file.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        let sent = self.transfer(report.to_vec(), limit, |file, buffer, overlapped| {
            // SAFETY: the buffer and `overlapped` are kept until the transfer is over (`Transfer`).
            unsafe {
                DeviceIoControl(
                    file,
                    IOCTL_HID_SET_FEATURE,
                    buffer.as_ptr().cast(),
                    buffer.len() as u32,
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
        let read = self.transfer(vec![0; self.input], limit, |file, buffer, overlapped| {
            // SAFETY: as above.
            unsafe {
                ReadFile(
                    file,
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    ptr::null_mut(),
                    overlapped,
                )
            }
        })?;
        Ok(read.map(|(mut report, len)| {
            report.truncate(len);
            report
        }))
    }
}
