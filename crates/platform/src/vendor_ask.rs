//! Asks a keyboard something on a HID interface of its vendor (`led_core::HidPort`): one feature report out, input
//! reports in until the answer is among them. The interface is opened for the questions of one call, shared, so the
//! vendor's own programs keep working, and then closed.

use std::io;

use led_core::HidPort;

/// Asks the first board with these USB ids on its interface of `usage_page`; `read` puts the questions. Blocks for as
/// long as the board takes to answer, half a second a question at most: not for the engine thread.
#[cfg(windows)]
pub fn ask_board<T>(
    usb: (u16, u16),
    usage_page: u16,
    read: fn(&mut dyn HidPort) -> io::Result<T>,
) -> io::Result<T> {
    use crate::{system_events::parse_hid_path, vendor_keys::imp::present_hid};

    for path in present_hid()? {
        if parse_hid_path(&path).is_none_or(|id| (id.vid, id.pid) != usb) {
            continue;
        }
        if let Some(mut port) = imp::Port::open(&path, usage_page)? {
            return read(&mut port);
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

#[cfg(not(windows))]
pub fn ask_board<T>(
    _usb: (u16, u16),
    _usage_page: u16,
    _read: fn(&mut dyn HidPort) -> io::Result<T>,
) -> io::Result<T> {
    crate::unsupported()
}

#[cfg(windows)]
mod imp {
    use std::{
        io, mem,
        os::windows::io::{AsRawHandle, OwnedHandle},
        ptr,
        time::{Duration, Instant},
    };

    use led_core::HidPort;
    use widestring::U16CString;
    use windows_sys::Win32::{
        Devices::HumanInterfaceDevice::{HidD_FlushQueue, HidD_SetFeature},
        Foundation::{ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, WAIT_OBJECT_0},
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile},
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::WaitForSingleObject,
        },
    };

    use crate::vendor_keys::imp::{capabilities, create_file, event};

    /// How long an answer may take.
    const PATIENCE: Duration = Duration::from_millis(500);

    pub struct Port {
        file: OwnedHandle,
        ready: OwnedHandle,
        /// The lengths Windows wants, the report id counted.
        input: usize,
        feature: usize,
    }

    impl Port {
        /// `None`: another collection of the board, or one that takes no questions.
        pub fn open(path: &str, usage_page: u16) -> io::Result<Option<Self>> {
            let path = U16CString::from_str(path).map_err(io::Error::other)?;
            let caps = match capabilities(&path) {
                Ok(caps) => caps,
                Err(e) => {
                    log::debug!("cannot ask what a HID collection is: {e}");
                    return Ok(None);
                }
            };
            let (input, feature) = (caps.InputReportByteLength, caps.FeatureReportByteLength);
            if caps.UsagePage != usage_page || input == 0 || feature == 0 {
                return Ok(None);
            }
            Ok(Some(Self {
                file: create_file(&path, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED)?,
                ready: event()?,
                input: input.into(),
                feature: feature.into(),
            }))
        }

        /// The next input report, waited for until `end`.
        fn read(&self, end: Instant) -> io::Result<Vec<u8>> {
            let mut buffer = vec![0u8; self.input];
            let file = self.file.as_raw_handle();
            // SAFETY: OVERLAPPED is plain data; zero is a valid value.
            let mut overlapped: OVERLAPPED = unsafe { mem::zeroed() };
            overlapped.hEvent = self.ready.as_raw_handle();
            let mut read = 0u32;
            // SAFETY: `buffer` and `overlapped` live until the read is over: GetOverlappedResult below ends it.
            let done = unsafe {
                ReadFile(
                    file,
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    ptr::null_mut(),
                    &mut overlapped,
                )
            };
            if done == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(error);
                }
            }
            let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
            // SAFETY: an open event handle.
            let in_time = unsafe { WaitForSingleObject(self.ready.as_raw_handle(), left) };
            if in_time != WAIT_OBJECT_0 {
                // SAFETY: as above; waits until the cancelled read has let go of the buffer.
                unsafe {
                    CancelIoEx(file, &overlapped);
                    GetOverlappedResult(file, &overlapped, &mut read, 1);
                }
                return Err(io::ErrorKind::TimedOut.into());
            }
            // SAFETY: the event says the read is over.
            if unsafe { GetOverlappedResult(file, &overlapped, &mut read, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            buffer.truncate(read as usize);
            Ok(buffer)
        }
    }

    impl HidPort for Port {
        fn ask(
            &mut self,
            question: &[u8],
            is_answer: &dyn Fn(&[u8]) -> bool,
        ) -> io::Result<Vec<u8>> {
            if question.len() > self.feature {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let mut report = question.to_vec();
            report.resize(self.feature, 0);
            let file = self.file.as_raw_handle();
            // What came before the question is no answer to it.
            // SAFETY: an open HID handle.
            if unsafe { HidD_FlushQueue(file) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: an open HID handle and a buffer of the length passed.
            if unsafe { HidD_SetFeature(file, report.as_ptr().cast(), report.len() as u32) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let end = Instant::now() + PATIENCE;
            loop {
                let report = self.read(end)?;
                if is_answer(&report) {
                    return Ok(report);
                }
            }
        }
    }
}
