//! The keyboard on Windows: which HID collections there are, and overlapped reads and writes with a time limit, so a
//! keyboard that stops answering never holds up the caller.

#[cfg(windows)]
pub use windows::HidBus;

#[cfg(not(windows))]
pub use other::HidBus;

#[cfg(not(windows))]
mod other {
    use std::io;

    use crate::link::{Bus, Found, Port};

    pub struct HidBus;

    impl Bus for HidBus {
        fn list(&mut self) -> io::Result<Vec<Found>> {
            Ok(Vec::new())
        }

        fn open(&mut self, _: &Found) -> io::Result<Box<dyn Port>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{
        io, mem,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr,
        time::Duration,
    };

    use windows_sys::{
        Win32::{
            Devices::{
                DeviceAndDriverInstallation::{
                    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA,
                    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
                    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
                    SetupDiGetDeviceInterfaceDetailW,
                },
                HumanInterfaceDevice::{
                    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FlushQueue,
                    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid,
                    HidD_GetPreparsedData, HidD_GetProductString, HidP_GetCaps,
                    PHIDP_PREPARSED_DATA,
                },
            },
            Foundation::{
                ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
            },
            Storage::FileSystem::{
                CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
                OPEN_EXISTING, ReadFile, WriteFile,
            },
            System::{
                IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
                Threading::{CreateEventW, WaitForSingleObject},
            },
        },
        core::GUID,
    };

    use crate::{
        gate::{self, Collection},
        link::{Bus, Found, Location, Port},
        packet::{REPORT_LEN, Report},
    };

    pub struct HidBus;

    impl Bus for HidBus {
        fn list(&mut self) -> io::Result<Vec<Found>> {
            Ok(paths()?.into_iter().filter_map(describe).collect())
        }

        fn open(&mut self, found: &Found) -> io::Result<Box<dyn Port>> {
            gate::check(&found.collection).map_err(|r| io::Error::other(format!("{r:?}")))?;
            let handle = open(
                &found.at.0,
                GENERIC_READ | GENERIC_WRITE,
                FILE_FLAG_OVERLAPPED,
            )?;
            // SAFETY: an unnamed manual-reset event with default security.
            let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if event.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: a fresh handle that nothing else owns.
            let event = unsafe { OwnedHandle::from_raw_handle(event) };
            Ok(Box::new(HidPort { handle, event }))
        }
    }

    struct HidPort {
        handle: OwnedHandle,
        event: OwnedHandle,
    }

    impl HidPort {
        /// Starts one overlapped transfer and waits for it at most `timeout`. `None`: cancelled, nothing moved. The
        /// transfer is over when this returns, so the buffer `start` used may go.
        fn transfer(
            &mut self,
            timeout: Duration,
            start: impl FnOnce(*mut core::ffi::c_void, *mut OVERLAPPED) -> i32,
        ) -> io::Result<Option<u32>> {
            let handle = self.handle.as_raw_handle();
            // SAFETY: all-zero is a valid `OVERLAPPED`; it and the event outlive the transfer, which is finished or
            // cancelled and waited for before this function returns.
            unsafe {
                let mut overlapped: OVERLAPPED = mem::zeroed();
                overlapped.hEvent = self.event.as_raw_handle();
                let mut moved = 0;
                if start(handle, &mut overlapped) == 0 {
                    let error = io::Error::last_os_error();
                    if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                        return Err(error);
                    }
                }
                let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
                if WaitForSingleObject(overlapped.hEvent, millis) != WAIT_OBJECT_0 {
                    CancelIoEx(handle, &overlapped);
                    // It may have finished just before the cancel.
                    let done = GetOverlappedResult(handle, &overlapped, &mut moved, 1) != 0;
                    return Ok(done.then_some(moved));
                }
                if GetOverlappedResult(handle, &overlapped, &mut moved, 1) == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Some(moved))
            }
        }
    }

    impl Port for HidPort {
        fn write(&mut self, report: &Report, timeout: Duration) -> io::Result<()> {
            let bytes = report.bytes();
            // SAFETY: `bytes` is valid for its length until `transfer` returns.
            let sent = self.transfer(timeout, |handle, overlapped| unsafe {
                WriteFile(
                    handle,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    ptr::null_mut(),
                    overlapped,
                )
            })?;
            match sent {
                Some(_) => Ok(()),
                None => Err(io::ErrorKind::TimedOut.into()),
            }
        }

        fn read(&mut self, into: &mut [u8; REPORT_LEN], timeout: Duration) -> io::Result<bool> {
            let (buffer, len) = (into.as_mut_ptr(), into.len() as u32);
            // SAFETY: `into` is borrowed for the whole call and valid for `len` bytes.
            let got = self.transfer(timeout, |handle, overlapped| unsafe {
                ReadFile(handle, buffer, len, ptr::null_mut(), overlapped)
            })?;
            Ok(got.is_some_and(|n| n > 0))
        }

        fn flush(&mut self) {
            // SAFETY: the handle is open.
            unsafe { HidD_FlushQueue(self.handle.as_raw_handle()) };
        }
    }

    fn open(path: &[u16], access: u32, flags: u32) -> io::Result<OwnedHandle> {
        // SAFETY: `path` ends in a zero.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                flags,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a fresh handle that nothing else owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    struct DeviceList(HDEVINFO);

    impl Drop for DeviceList {
        fn drop(&mut self) {
            // SAFETY: the list came from `SetupDiGetClassDevsW` and is destroyed once.
            unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    /// The path of every present HID interface, zero at the end.
    fn paths() -> io::Result<Vec<Vec<u16>>> {
        let mut paths = Vec::new();
        // SAFETY: every pointer is to a live local, and the sizes given are those of the buffers.
        unsafe {
            let mut guid: GUID = mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let set = SetupDiGetClassDevsW(
                &guid,
                ptr::null(),
                ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            );
            if set == INVALID_HANDLE_VALUE as HDEVINFO {
                return Err(io::Error::last_os_error());
            }
            let list = DeviceList(set);
            for index in 0.. {
                let mut data: SP_DEVICE_INTERFACE_DATA = mem::zeroed();
                data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
                if SetupDiEnumDeviceInterfaces(list.0, ptr::null(), &guid, index, &mut data) == 0 {
                    break;
                }
                let mut size = 0;
                SetupDiGetDeviceInterfaceDetailW(
                    list.0,
                    &data,
                    ptr::null_mut(),
                    0,
                    &mut size,
                    ptr::null_mut(),
                );
                if (size as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
                    continue;
                }
                // `u32`s, for the alignment of the structure.
                let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
                let detail = buffer
                    .as_mut_ptr()
                    .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    list.0,
                    &data,
                    detail,
                    size,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ) == 0
                {
                    continue;
                }
                let start = (&raw const (*detail).DevicePath).cast::<u16>();
                let mut path = Vec::new();
                while *start.add(path.len()) != 0 {
                    path.push(*start.add(path.len()));
                }
                path.push(0);
                paths.push(path);
            }
        }
        Ok(paths)
    }

    struct Preparsed(PHIDP_PREPARSED_DATA);

    impl Drop for Preparsed {
        fn drop(&mut self) {
            // SAFETY: the data came from `HidD_GetPreparsedData` and is freed once.
            unsafe { HidD_FreePreparsedData(self.0) };
        }
    }

    /// `None` for another vendor's device or one that cannot be asked. Opened without access rights: nothing is sent.
    fn describe(path: Vec<u16>) -> Option<Found> {
        let handle = open(&path, 0, 0).ok()?;
        let device = handle.as_raw_handle();
        // SAFETY: the handle is open, and every out pointer is to a live local of the type the call writes.
        let collection = unsafe {
            let mut attributes: HIDD_ATTRIBUTES = mem::zeroed();
            attributes.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
            if HidD_GetAttributes(device, &mut attributes) == 0 || attributes.VendorID != gate::VID
            {
                return None;
            }
            let mut data: PHIDP_PREPARSED_DATA = 0;
            if HidD_GetPreparsedData(device, &mut data) == 0 {
                return None;
            }
            let data = Preparsed(data);
            let mut caps: HIDP_CAPS = mem::zeroed();
            if HidP_GetCaps(data.0, &mut caps) != HIDP_STATUS_SUCCESS {
                return None;
            }
            let mut name = [0u16; 128];
            // One unit short, so the text always ends in a zero.
            let named = HidD_GetProductString(
                device,
                name.as_mut_ptr().cast(),
                (size_of_val(&name) - 2) as u32,
            ) != 0;
            let end = name.iter().position(|&c| c == 0).unwrap_or(0);
            let product = if named {
                String::from_utf16_lossy(&name[..end])
            } else {
                String::new()
            };
            Collection {
                vid: attributes.VendorID,
                pid: attributes.ProductID,
                version: attributes.VersionNumber,
                product,
                usage_page: caps.UsagePage,
                usage: caps.Usage,
                input_len: caps.InputReportByteLength,
                output_len: caps.OutputReportByteLength,
                feature_len: caps.FeatureReportByteLength,
            }
        };
        Some(Found {
            collection,
            at: Location(path),
        })
    }
}
