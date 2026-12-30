//! The vendor interfaces as Windows has them, all input and output overlapped, so that every wait has an end.

use std::{
    io,
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr,
    rc::Rc,
    time::{Duration, Instant},
};

use widestring::U16CString;
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile},
    System::IO::DeviceIoControl,
};

use super::{ANSWER, Bus, Collection, Wire};
use crate::{
    hid::{
        interface::{capabilities, create_file, present_hid},
        transfer::{Port, Stuck, signalled_within},
    },
    system_events::{parse_hid_path, present_usb},
};

/// `IOCTL_HID_SET_FEATURE` (`hidclass.h`: `HID_IN_CTL_CODE(100)`), which `windows-sys` does not have. `HidD_SetFeature`
/// is this without a time limit.
const IOCTL_HID_SET_FEATURE: u32 = 0x000B_0191;
/// `IOCTL_HID_FLUSH_QUEUE` (`hidclass.h`: `HID_CTL_CODE(101)`): `HidD_FlushQueue` is this without a time limit.
const IOCTL_HID_FLUSH_QUEUE: u32 = 0x000B_0197;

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
