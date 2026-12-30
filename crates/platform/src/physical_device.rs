//! Which physical USB device a HID interface belongs to: two keyboards of one model differ only in this.

/// One physical device for as long as it stays plugged in: its node in Windows' device tree.
pub type PhysicalDevice = u32;

/// `USB\VID_…&PID_…\…`: the device itself, not one of its interfaces (`&MI_…`) and not the HID nodes below them.
#[cfg(any(windows, test))]
fn is_usb_device(instance_id: &str) -> bool {
    let id = instance_id.to_ascii_uppercase();
    id.starts_with(r"USB\") && !id.contains("&MI_")
}

#[cfg(windows)]
pub(crate) use imp::{arrived, of_interface};

#[cfg(windows)]
mod imp {
    use std::{mem, ptr};

    use widestring::{U16CStr, U16CString};
    use windows_sys::Win32::Devices::{
        DeviceAndDriverInstallation::{
            CM_Get_DevNode_PropertyW, CM_Get_Device_IDW, CM_Get_Device_Interface_PropertyW,
            CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
            MAX_DEVICE_ID_LEN,
        },
        Properties::{DEVPKEY_Device_InstanceId, DEVPKEY_Device_LastArrivalDate},
    };

    use super::{PhysicalDevice, is_usb_device};

    /// When the device last arrived, as a `FILETIME`: later after each replug.
    pub(crate) fn arrived(device: PhysicalDevice) -> Option<u64> {
        let mut time = [0u8; 8];
        let mut size = time.len() as u32;
        let mut kind = 0;
        // SAFETY: `time` has `size` bytes; the other pointers are valid for the call.
        let got = unsafe {
            CM_Get_DevNode_PropertyW(
                device,
                &DEVPKEY_Device_LastArrivalDate,
                &mut kind,
                time.as_mut_ptr(),
                &mut size,
                0,
            )
        };
        (got == CR_SUCCESS).then(|| u64::from_le_bytes(time))
    }

    /// A device instance id with its NUL.
    type Id = [u16; MAX_DEVICE_ID_LEN as usize + 1];

    /// The USB device the HID interface at `path` belongs to, found among its parents. `None` when Windows does not
    /// say, or there is none (a Bluetooth keyboard may give the radio's: no key interface is on one).
    pub(crate) fn of_interface(path: &str) -> Option<PhysicalDevice> {
        let path = U16CString::from_str(path).ok()?;
        let mut id: Id = [0; MAX_DEVICE_ID_LEN as usize + 1];
        let mut size = mem::size_of::<Id>() as u32;
        let mut kind = 0;
        // SAFETY: `path` is NUL-terminated; `id` has `size` bytes; the other pointers are valid for the call.
        let got = unsafe {
            CM_Get_Device_Interface_PropertyW(
                path.as_ptr(),
                &DEVPKEY_Device_InstanceId,
                &mut kind,
                id.as_mut_ptr().cast(),
                &mut size,
                0,
            )
        };
        if got != CR_SUCCESS {
            return None;
        }
        let mut node = 0;
        // SAFETY: the call above wrote a NUL-terminated id.
        if unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) }
            != CR_SUCCESS
        {
            return None;
        }
        loop {
            // SAFETY: `id` has the length passed, in characters.
            if unsafe { CM_Get_Device_IDW(node, id.as_mut_ptr(), id.len() as u32, 0) } != CR_SUCCESS
            {
                return None;
            }
            if is_usb_device(&U16CStr::from_slice_truncate(&id).ok()?.to_string_lossy()) {
                return Some(node);
            }
            let child = node;
            // SAFETY: a valid out pointer; fails at the root of the tree.
            if unsafe { CM_Get_Parent(ptr::from_mut(&mut node), child, 0) } != CR_SUCCESS {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_node_of_the_whole_usb_device_counts() {
        assert!(is_usb_device(r"USB\VID_31E3&PID_1322\A01B2"));
        assert!(!is_usb_device(r"USB\VID_31E3&PID_1322&MI_01\7&1f2e&0&0001"));
        assert!(!is_usb_device(r"HID\VID_31E3&PID_1322&MI_01\8&1f2e&0&0000"));
        assert!(!is_usb_device(r"ROOT\RDP_KBD\0000"));
    }
}
