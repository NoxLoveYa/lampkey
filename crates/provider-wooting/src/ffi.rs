// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at http://mozilla.org/MPL/2.0/.
//
// Declarations derived from src/wooting-rgb-sdk.h and src/wooting-usb.h of the Wooting RGB SDK,
// tag v1.8.0, Copyright 2018 Wooting Technologies B.V.
// Source: https://github.com/WootingKb/wooting-rgb-sdk/tree/v1.8.0

//! The slice of the Wooting RGB SDK C API this crate calls, loaded from the DLL at run time.

use std::{
    ffi::{CStr, c_char},
    marker::PhantomData,
    path::Path,
};

use led_core::ProviderError;
use libloading::Library;

/// `WOOTING_USB_META`. Enums are `i32` here: an out-of-range value must not become a Rust enum.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawMeta {
    pub connected: bool,
    pub model: *const c_char,
    pub max_rows: u8,
    pub max_columns: u8,
    pub led_index_max: u8,
    /// `WOOTING_DEVICE_TYPE`.
    pub device_type: i32,
    pub v2_interface: bool,
    /// `WOOTING_DEVICE_LAYOUT`, -1 when unknown.
    pub layout: i32,
    pub uses_small_packets: bool,
    pub uses_multi_report: bool,
}

impl RawMeta {
    /// The model name; the SDK points `model` at a static string.
    pub fn model_name(&self) -> String {
        if self.model.is_null() {
            return String::new();
        }
        // Safety: non-null `model` is a NUL-terminated static string inside the loaded DLL.
        unsafe { CStr::from_ptr(self.model) }
            .to_string_lossy()
            .into_owned()
    }
}

type VoidCb = Option<extern "C" fn()>;

/// The loaded SDK. Keeps the library mapped for as long as the function pointers live.
pub struct Sdk {
    kbd_connected: unsafe extern "C" fn() -> bool,
    set_disconnected_cb: unsafe extern "C" fn(VoidCb),
    reset: unsafe extern "C" fn() -> bool,
    reset_rgb: unsafe extern "C" fn() -> bool,
    close: unsafe extern "C" fn() -> bool,
    array_set_full: unsafe extern "C" fn(*const u8) -> bool,
    array_update_keyboard: unsafe extern "C" fn() -> bool,
    device_count: unsafe extern "C" fn() -> u8,
    get_device_meta: unsafe extern "C" fn(u8) -> *const RawMeta,
    select_device: unsafe extern "C" fn(u8) -> bool,
    _lib: Library,
    /// The SDK is global state and not thread-safe: `Sdk` may move to another thread, never be shared.
    _not_sync: PhantomData<*const ()>,
}

// Safety: `Sdk` only holds function pointers and the mapped library. The engine moves it to its thread once and
// calls it from there alone (the `Provider` contract); `_not_sync` keeps it from being shared.
unsafe impl Send for Sdk {}

fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    #[cfg(windows)]
    {
        use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WinLibrary};
        // The SDK imports only System32 DLLs, so neither the DLL's folder nor the application folder is searched.
        // Safety: loading runs the DLL's initializers; the caller verified the file's hash and holds it open.
        unsafe { WinLibrary::load_with_flags(path, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map(Library::from)
    }
    #[cfg(not(windows))]
    {
        // Safety: as above.
        unsafe { Library::new(path) }
    }
}

impl Sdk {
    /// Loads the library at an absolute `path` and resolves every function this crate uses.
    pub fn open(path: &Path) -> Result<Sdk, ProviderError> {
        let lib = open_library(path)
            .map_err(|e| ProviderError::LoadFailed(format!("{}: {e}", path.display())))?;
        // Safety: each name and signature below matches the v1.8.0 headers.
        unsafe {
            Ok(Sdk {
                kbd_connected: sym(&lib, "wooting_rgb_kbd_connected")?,
                set_disconnected_cb: sym(&lib, "wooting_rgb_set_disconnected_cb")?,
                reset: sym(&lib, "wooting_rgb_reset")?,
                reset_rgb: sym(&lib, "wooting_rgb_reset_rgb")?,
                close: sym(&lib, "wooting_rgb_close")?,
                array_set_full: sym(&lib, "wooting_rgb_array_set_full")?,
                array_update_keyboard: sym(&lib, "wooting_rgb_array_update_keyboard")?,
                device_count: sym(&lib, "wooting_usb_device_count")?,
                get_device_meta: sym(&lib, "wooting_usb_get_device_meta")?,
                select_device: sym(&lib, "wooting_usb_select_device")?,
                _lib: lib,
                _not_sync: PhantomData,
            })
        }
    }

    /// Finds keyboards if no handle is open yet; true when at least one is connected.
    pub fn kbd_connected(&self) -> bool {
        // Safety: no arguments; the SDK is only used from one thread.
        unsafe { (self.kbd_connected)() }
    }

    /// The callback runs after a failed write, on the writing thread.
    pub fn set_disconnected_cb(&self, cb: extern "C" fn()) {
        // Safety: `cb` is a plain `extern "C"` fn that never unwinds.
        unsafe { (self.set_disconnected_cb)(Some(cb)) }
    }

    /// Restores the boards' own lighting and closes every handle.
    pub fn reset(&self) -> bool {
        // Safety: no arguments.
        unsafe { (self.reset)() }
    }

    /// Restores the own lighting of the selected board only; every handle stays open.
    pub fn reset_rgb(&self) -> bool {
        // Safety: no arguments.
        unsafe { (self.reset_rgb)() }
    }

    /// Same as [`Sdk::reset`] in v1.8.0 (`wooting_rgb_reset` calls `wooting_rgb_close`).
    pub fn close(&self) -> bool {
        // Safety: no arguments.
        unsafe { (self.close)() }
    }

    pub fn device_count(&self) -> u8 {
        // Safety: no arguments.
        unsafe { (self.device_count)() }
    }

    /// A copy of the meta of device `index`, `None` when out of range.
    pub fn device_meta(&self, index: u8) -> Option<RawMeta> {
        // Safety: the SDK returns NULL or a pointer into its static meta array.
        let ptr = unsafe { (self.get_device_meta)(index) };
        // Safety: non-null means a valid, initialized `WOOTING_USB_META`.
        unsafe { ptr.as_ref() }.copied()
    }

    pub fn select_device(&self, index: u8) -> bool {
        // Safety: any index is accepted, out of range returns false.
        unsafe { (self.select_device)(index) }
    }

    /// Copies 6 rows x 21 columns x 3 bytes into the selected device's buffer, row-major.
    pub fn array_set_full(&self, buf: &[u8; crate::buffer::BUF_LEN]) -> bool {
        // Safety: the SDK reads exactly `WOOTING_RGB_ROWS * WOOTING_RGB_COLS * 3` = `buf.len()` bytes.
        unsafe { (self.array_set_full)(buf.as_ptr()) }
    }

    /// Sends the selected device's buffer. False on a failed write (the SDK then drops all handles).
    pub fn array_update_keyboard(&self) -> bool {
        // Safety: no arguments.
        unsafe { (self.array_update_keyboard)() }
    }
}

/// Safety: `T` must be the exact function pointer type of the export `name`.
unsafe fn sym<T: Copy>(lib: &Library, name: &str) -> Result<T, ProviderError> {
    // Safety: forwarded to the caller.
    unsafe { lib.get::<T>(name.as_bytes()) }
        .map(|s| *s)
        .map_err(|e| ProviderError::LoadFailed(format!("missing export {name}: {e}")))
}
