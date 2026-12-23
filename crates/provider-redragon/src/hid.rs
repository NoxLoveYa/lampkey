//! The keyboard on Windows: which HID collections there are, and the one way to send to one of them.

use std::{
    collections::BTreeMap,
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};

use led_core::Rgb;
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
                HIDD_ATTRIBUTES, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS,
                HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
                HidD_GetProductString, HidD_SetFeature, HidP_Feature, HidP_GetButtonCaps,
                HidP_GetCaps, HidP_GetValueCaps, PHIDP_PREPARSED_DATA,
            },
        },
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    },
    core::GUID,
};

use crate::{
    gate::{self, Collection},
    report::{self, SLOTS},
};

/// One HID collection of a connected device. Its path stays private: it can hold a serial number.
pub struct Interface {
    pub collection: Collection,
    path: Vec<u16>,
}

impl Interface {
    /// Opens the collection for lighting; refuses every collection [`gate::check`] refuses.
    pub fn open(&self) -> io::Result<Keyboard> {
        gate::check(&self.collection).map_err(|r| io::Error::other(format!("{r:?}")))?;
        open(&self.path, GENERIC_READ | GENERIC_WRITE).map(Keyboard)
    }
}

pub struct Keyboard(OwnedHandle);

impl Keyboard {
    /// The only call in this crate that sends anything to a device. It builds report 8 (live light, no flash) itself
    /// and takes colours only, so reports 5 and 6, which read and write flash, cannot be sent.
    pub fn send(&self, colours: &[Rgb; SLOTS]) -> io::Result<()> {
        let report = report::live(colours);
        // SAFETY: the handle is open and the buffer is valid for the length passed.
        let sent = unsafe {
            HidD_SetFeature(
                self.0.as_raw_handle(),
                report.as_ptr().cast(),
                report.len() as u32,
            )
        };
        if sent != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

/// Every HID collection that can be asked about. Opened without access rights: nothing is sent.
pub fn interfaces() -> io::Result<Vec<Interface>> {
    let paths = paths()?;
    Ok(paths.into_iter().filter_map(describe).collect())
}

fn open(path: &[u16], access: u32) -> io::Result<OwnedHandle> {
    // SAFETY: `path` ends in a zero.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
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

fn describe(path: Vec<u16>) -> Option<Interface> {
    let handle = open(&path, 0).ok()?;
    let device = handle.as_raw_handle();
    // SAFETY: the handle is open, and every out pointer is to a live local of the type the call writes.
    let collection = unsafe {
        let mut attributes: HIDD_ATTRIBUTES = mem::zeroed();
        attributes.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        if HidD_GetAttributes(device, &mut attributes) == 0 {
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
        let mut product = String::new();
        if (attributes.VendorID, attributes.ProductID) == (gate::VID, gate::PID) {
            let mut name = [0u16; 128];
            // One unit short, so the text always ends in a zero.
            if HidD_GetProductString(
                device,
                name.as_mut_ptr().cast(),
                (size_of_val(&name) - 2) as u32,
            ) != 0
            {
                let end = name.iter().position(|&c| c == 0).unwrap_or(0);
                product = String::from_utf16_lossy(&name[..end]);
            }
        }
        Collection {
            vid: attributes.VendorID,
            pid: attributes.ProductID,
            version: attributes.VersionNumber,
            product,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            feature_len: caps.FeatureReportByteLength,
            features: feature_bits(data.0, &caps),
        }
    };
    Some(Interface { collection, path })
}

/// # Safety
/// `data` is live preparsed data and `caps` is what `HidP_GetCaps` said about it.
unsafe fn feature_bits(data: PHIDP_PREPARSED_DATA, caps: &HIDP_CAPS) -> BTreeMap<u8, u32> {
    let mut bits = BTreeMap::new();
    // SAFETY: each array has the length that is passed with it, and all-zero is a valid value of both types.
    unsafe {
        let mut count = caps.NumberFeatureValueCaps;
        let mut values: Vec<HIDP_VALUE_CAPS> = vec![mem::zeroed(); count.into()];
        if count > 0
            && HidP_GetValueCaps(HidP_Feature, values.as_mut_ptr(), &mut count, data)
                == HIDP_STATUS_SUCCESS
        {
            for cap in values.iter().take(count.into()).filter(|c| c.IsAlias == 0) {
                *bits.entry(cap.ReportID).or_default() +=
                    u32::from(cap.BitSize) * u32::from(cap.ReportCount);
            }
        }
        let mut count = caps.NumberFeatureButtonCaps;
        let mut buttons: Vec<HIDP_BUTTON_CAPS> = vec![mem::zeroed(); count.into()];
        if count > 0
            && HidP_GetButtonCaps(HidP_Feature, buttons.as_mut_ptr(), &mut count, data)
                == HIDP_STATUS_SUCCESS
        {
            for cap in buttons.iter().take(count.into()).filter(|c| c.IsAlias == 0) {
                let range = if cap.IsRange != 0 {
                    let r = cap.Anonymous.Range;
                    r.UsageMax.saturating_sub(r.UsageMin) + 1
                } else {
                    1
                };
                // One bit per button.
                *bits.entry(cap.ReportID).or_default() += u32::from(range.max(cap.ReportCount));
            }
        }
    }
    bits
}
