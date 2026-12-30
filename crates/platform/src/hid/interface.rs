//! Finds the HID interfaces, opens one and asks what it is.

use std::{
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};

use widestring::U16CString;
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::{
        GUID_DEVINTERFACE_HID, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData,
        HidD_GetPreparsedData, HidP_GetCaps,
    },
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
};

use crate::system_events::{self, parse_hid_path};

/// The paths of the HID interfaces present right now.
pub fn present_hid() -> io::Result<Vec<String>> {
    system_events::present_interfaces(&GUID_DEVINTERFACE_HID)
}

pub fn create_file(path: &U16CString, access: u32, flags: u32) -> io::Result<OwnedHandle> {
    // SAFETY: `path` is NUL-terminated; null security attributes and template are allowed.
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
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// A HID collection that is present.
pub struct Present {
    pub path: String,
    pub usb: (u16, u16),
    pub caps: HIDP_CAPS,
}

/// The HID collections of the devices with these USB ids. One that cannot be asked is left out: with that one unseen it
/// is none that may be opened, and nothing is sent to it.
pub fn collections(ids: &[(u16, u16)]) -> io::Result<Vec<Present>> {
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
            Ok(caps) => out.push(Present { path, usb, caps }),
            Err(e) => log::debug!("cannot ask what a HID collection is: {e}"),
        }
    }
    Ok(out)
}

/// What the HID collection at `path` is.
pub fn capabilities(path: &U16CString) -> io::Result<HIDP_CAPS> {
    // No access rights: enough to ask what the collection is, also for a keyboard one.
    let query = create_file(path, 0, 0)?;
    let mut data = 0;
    // SAFETY: an open HID handle and a valid out pointer.
    if unsafe { HidD_GetPreparsedData(query.as_raw_handle(), &mut data) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: HIDP_CAPS is plain numbers; zero is a valid value.
    let mut caps: HIDP_CAPS = unsafe { mem::zeroed() };
    // SAFETY: `data` came from HidD_GetPreparsedData and is freed once, after its last use.
    let status = unsafe {
        let status = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        status
    };
    if status != HIDP_STATUS_SUCCESS {
        return Err(io::Error::other("cannot read the HID capabilities"));
    }
    Ok(caps)
}
