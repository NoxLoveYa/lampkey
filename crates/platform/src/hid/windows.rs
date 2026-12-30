//! The interfaces for light as Windows has them.

use std::{io, time::Duration};

use led_core::SendBy;

use super::{
    gate::{Bus, Collection},
    interface::{Present, collections},
    link::Wire,
    transfer::{Port, Stuck, open_port},
};
use crate::{physical_device, system_events::present_usb};

pub(super) struct System;

impl Bus for System {
    type Wire = Light;

    fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
        Ok(present_usb()?.iter().map(|u| (u.vid, u.pid)).collect())
    }

    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
        let found = collections(ids)?.into_iter();
        Ok(found
            .map(|Present { path, usb, caps }| {
                let device = physical_device::of_interface(&path);
                Collection {
                    path,
                    usb,
                    usage_page: caps.UsagePage,
                    usage: caps.Usage,
                    input_report: caps.InputReportByteLength,
                    output_report: caps.OutputReportByteLength,
                    feature_report: caps.FeatureReportByteLength,
                    device,
                    arrived: device.and_then(physical_device::arrived).unwrap_or(0),
                }
            })
            .collect())
    }

    fn open(&self, collection: &Collection, send: SendBy) -> io::Result<Light> {
        let input = collection.input_report.into();
        let port = open_port(&collection.path, input, Stuck::default())?;
        let feature = collection.feature_report.into();
        Ok(Light {
            port,
            send,
            feature,
        })
    }
}

/// A port, and how its reports go out.
pub(super) struct Light {
    port: Port,
    send: SendBy,
    /// The length of a feature report of the interface.
    feature: usize,
}

impl Light {
    /// A transfer that was over only as it was cancelled missed its limit all the same.
    fn in_time<T>(&self, done: T) -> io::Result<T> {
        match self.port.late {
            true => Err(io::ErrorKind::TimedOut.into()),
            false => Ok(done),
        }
    }
}

impl Wire for Light {
    fn now(&self) -> Duration {
        self.port.opened.elapsed()
    }

    fn drain(&mut self, limit: Duration) -> io::Result<()> {
        self.port.flush(limit)?;
        self.in_time(())
    }

    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        match self.send {
            SendBy::Feature => self.port.set_feature(report, limit)?,
            SendBy::Output { .. } => self.port.write(report, limit)?,
        }
        self.in_time(())
    }

    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
        let report = self.port.read(limit)?;
        // No report at all is told as that; one that came as the wait was given up is too late.
        match report {
            Some(report) => self.in_time(Some(report)),
            // The wait was cancelled and the port is as before: a question may go unanswered.
            None => {
                self.port.late = false;
                Ok(None)
            }
        }
    }

    fn feature(&mut self, id: u8, limit: Duration) -> io::Result<Vec<u8>> {
        let report = self.port.get_feature(id, self.feature, limit)?;
        self.in_time(report)
    }

    fn sleep(&mut self, time: Duration) {
        // On the thread that has the turn. std waits with a high-resolution timer of Windows where there is one, so
        // a few milliseconds are a few also while the system ticks every 15.6 ms.
        std::thread::sleep(time);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        os::windows::io::{FromRawHandle, OwnedHandle},
        ptr,
    };

    use widestring::U16CString;
    use windows_sys::Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX},
        System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT},
    };

    use super::{super::interface::create_file, *};

    /// A pipe stands in for the device: its other end, and ours.
    fn pipe() -> (File, OwnedHandle) {
        let path = format!(r"\\.\pipe\lampkey-test-read-{}", std::process::id());
        let path = U16CString::from_str(path).unwrap();
        // SAFETY: `path` is NUL-terminated; default security.
        let server = unsafe {
            CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_WAIT,
                1,
                64,
                64,
                0,
                ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let access = GENERIC_READ | GENERIC_WRITE;
        let client = create_file(&path, access, FILE_FLAG_OVERLAPPED).unwrap();
        // SAFETY: a new handle that nothing else owns.
        (unsafe { File::from_raw_handle(server) }, client)
    }

    #[test]
    fn a_report_goes_out_after_a_wait_that_no_report_ended() {
        let (_device, client) = pipe();
        let mut light = Light {
            port: Port::new("pipe".into(), client, 8, Stuck::default()),
            send: SendBy::Output { report: 8 },
            feature: 0,
        };
        assert_eq!(light.receive(Duration::from_millis(20)).unwrap(), None);
        light.send(&[1; 8], Duration::from_secs(30)).unwrap();
    }
}
