//! Synthetic key presses. Left Ctrl alone does nothing in any program, so a test can press it while the owner works.

use led_core::KeyId;

/// The key `press` and `release` send.
pub const KEY: KeyId = KeyId::ControlLeft;

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, SendInput,
    };

    /// Set 1 scan code of Left Ctrl.
    const SCAN: u16 = 0x1D;

    pub fn send(up: bool) {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: SCAN,
                    dwFlags: KEYEVENTF_SCANCODE | if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: one fully initialised INPUT and its true size.
        let sent = unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
        assert_eq!(sent, 1, "SendInput was blocked");
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn send(_up: bool) {
        panic!("key injection is only implemented for Windows");
    }
}

pub fn press() {
    imp::send(false);
}

pub fn release() {
    imp::send(true);
}
