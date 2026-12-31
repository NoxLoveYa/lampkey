//! The reports of an open interface, each sent or awaited within a limit.

use std::{io, ptr, time::Duration};

use windows_sys::Win32::{
    Storage::FileSystem::{ReadFile, WriteFile},
    System::IO::DeviceIoControl,
};

use super::transfer::Port;

/// `IOCTL_HID_SET_FEATURE` (`hidclass.h`: `HID_IN_CTL_CODE(100)`), which `windows-sys` does not have. `HidD_SetFeature`
/// is this without a time limit.
const IOCTL_HID_SET_FEATURE: u32 = 0x000B_0191;
/// `IOCTL_HID_GET_FEATURE` (`hidclass.h`: `HID_OUT_CTL_CODE(100)`): `HidD_GetFeature` is this without a time limit.
const IOCTL_HID_GET_FEATURE: u32 = 0x000B_0192;
/// `IOCTL_HID_FLUSH_QUEUE` (`hidclass.h`: `HID_CTL_CODE(101)`): `HidD_FlushQueue` is this without a time limit.
const IOCTL_HID_FLUSH_QUEUE: u32 = 0x000B_0197;

fn timed_out() -> io::Error {
    io::ErrorKind::TimedOut.into()
}

impl Port {
    /// Empties the queue of input reports of this handle in Windows.
    pub fn flush(&mut self, limit: Duration) -> io::Result<()> {
        let flushed = self.transfer(Vec::new(), limit, |file, _, _, overlapped| {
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
        flushed.map(drop).ok_or_else(timed_out)
    }

    /// Sends a feature report.
    pub fn set_feature(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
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
        sent.map(drop).ok_or_else(timed_out)
    }

    /// The feature report `id`, `length` bytes with the id in front. Windows does not count the id of an unnumbered
    /// report among the bytes it got, so the whole buffer is given, as `HidD_GetFeature` does.
    pub fn get_feature(&mut self, id: u8, length: usize, limit: Duration) -> io::Result<Vec<u8>> {
        let mut report = vec![0; length.max(1)];
        report[0] = id;
        let got = self.transfer(report, limit, |file, buffer, len, overlapped| {
            // SAFETY: the buffer and `overlapped` are kept until the transfer is over (`Transfer`). The one buffer is
            // both what goes in, for the id, and what comes out.
            unsafe {
                DeviceIoControl(
                    file,
                    IOCTL_HID_GET_FEATURE,
                    buffer.cast_const().cast(),
                    len,
                    buffer.cast(),
                    len,
                    ptr::null_mut(),
                    overlapped,
                )
            }
        })?;
        got.map(|(report, _)| report).ok_or_else(timed_out)
    }

    /// Sends an output report.
    pub fn write(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        let sent = self.transfer(report.to_vec(), limit, |file, buffer, len, overlapped| {
            // SAFETY: the buffer and `overlapped` are kept until the transfer is over (`Transfer`).
            unsafe { WriteFile(file, buffer.cast_const(), len, ptr::null_mut(), overlapped) }
        })?;
        sent.map(drop).ok_or_else(timed_out)
    }

    /// The next input report. `None`: none came within `limit`.
    pub fn read(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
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
    use std::{
        fs::File,
        io::Read,
        os::windows::io::{FromRawHandle, OwnedHandle},
    };

    use widestring::U16CString;
    use windows_sys::Win32::{
        Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_OVERLAPPED, PIPE_ACCESS_INBOUND},
        System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT},
    };

    use super::{
        super::{interface::create_file, transfer::Stuck},
        *,
    };

    /// A pipe stands in for the device: what the port writes is read at the other end.
    fn pipe() -> (File, OwnedHandle) {
        let path = format!(r"\\.\pipe\lampkey-test-write-{}", std::process::id());
        let path = U16CString::from_str(path).unwrap();
        // SAFETY: `path` is NUL-terminated; default security.
        let server = unsafe {
            CreateNamedPipeW(
                path.as_ptr(),
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE | PIPE_WAIT,
                1,
                64,
                64,
                0,
                ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let client = create_file(&path, GENERIC_WRITE, FILE_FLAG_OVERLAPPED).unwrap();
        // SAFETY: a new handle that nothing else owns.
        (unsafe { File::from_raw_handle(server) }, client)
    }

    #[test]
    fn an_output_report_arrives_and_one_that_is_not_taken_is_cancelled() {
        let (mut device, client) = pipe();
        let mut port = Port::new("pipe".into(), client, 8, Stuck::default());
        port.write(&[1, 2, 3], Duration::from_secs(30)).unwrap();
        let mut report = [0; 3];
        device.read_exact(&mut report).unwrap();
        assert_eq!(report, [1, 2, 3]);
        assert!(!port.late);
        // More than the pipe holds, and nobody reads.
        let held = port.write(&[0; 1 << 20], Duration::from_millis(20));
        assert_eq!(held.map_err(|e| e.kind()), Err(io::ErrorKind::TimedOut));
        assert!(port.late && !port.dead, "it was cancelled");
    }
}
