//! Millisecond timer resolution for as long as the daemon animates.
//!
//! Windows wakes a sleeping thread on its clock tick, 15.6 ms by default, so a 30 fps animation that waits
//! `33 ms - write time` ends up at 47 ms per frame. While a [`FineTimer`] exists the tick is 1 ms. The daemon holds one
//! only while a scene has a timer: a static profile keeps the default, which costs nothing.

/// Holds the finer timer resolution until dropped.
pub struct FineTimer(());

impl FineTimer {
    /// Never fails: without the finer resolution the animation only runs at a coarser pace.
    pub fn begin() -> Self {
        imp::begin();
        Self(())
    }
}

impl Drop for FineTimer {
    fn drop(&mut self) {
        imp::end();
    }
}

#[cfg(windows)]
mod imp {
    use std::mem::size_of;

    use windows_sys::Win32::{
        Media::{timeBeginPeriod, timeEndPeriod},
        System::Threading::{
            GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
            ProcessPowerThrottling, SetProcessInformation,
        },
    };

    pub fn begin() {
        // Windows 11 ignores the request of a process whose windows are hidden or occluded, which is all a tray
        // process has, unless it opts out of that.
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        // SAFETY: `state` is a valid PROCESS_POWER_THROTTLING_STATE and the size is its own. A failure (an older
        // Windows) is harmless: the request below then behaves as it always did.
        unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                std::ptr::from_ref(&state).cast(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
        }
        // SAFETY: plain call; paired with `timeEndPeriod` in `end`.
        unsafe { timeBeginPeriod(1) };
    }

    pub fn end() {
        // SAFETY: matches the `timeBeginPeriod(1)` of `begin`.
        unsafe { timeEndPeriod(1) };
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn begin() {}
    pub fn end() {}
}
