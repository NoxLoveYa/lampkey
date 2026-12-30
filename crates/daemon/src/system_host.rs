//! The engine's `Host` in the real process: Raw Input on the main thread, the tray, and the logger.

use std::{sync::Mutex, time::Duration};

use led_core::{Answered, FnInterface, FnLayer, KeySetup, Pending, Settings, settings::LogLevel};
use log::LevelFilter;
use platform::{
    raw_input::{KeyNeeds, RawInputHandle},
    timer::FineTimer,
    tray::{Notice, TrayHandle, TrayModel},
};

use crate::engine::Host;

/// The environment's log level, when set, wins over the setting (it is for debugging a run).
const LOG_ENV: &str = "LAMPKEY_LOG";

pub struct SystemHost {
    tray: TrayHandle,
    input: Mutex<Input>,
    /// Held while the engine has a timer.
    fine: Mutex<Option<FineTimer>>,
}

#[derive(Default)]
struct Input {
    /// `None` until the main thread has made the window (or when it could not).
    handle: Option<RawInputHandle>,
    wanted: KeyNeeds,
}

impl SystemHost {
    pub fn new(tray: TrayHandle) -> Self {
        Self {
            tray,
            input: Mutex::default(),
            fine: Mutex::default(),
        }
    }

    /// Connects the Raw Input window. What the engine asked for earlier is asked of it now.
    pub fn attach_input(&self, handle: RawInputHandle) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        if input.wanted.any() {
            handle.set_needs(input.wanted);
        }
        input.handle = Some(handle);
    }
}

impl Host for SystemHost {
    fn input_needs(&self, needs: KeyNeeds) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        input.wanted = needs;
        log::debug!(
            "raw input {}",
            if needs.any() {
                "registered"
            } else {
                "unregistered"
            }
        );
        if let Some(handle) = &input.handle {
            handle.set_needs(needs);
        }
    }

    fn check_held_keys(&self) {
        if let Some(handle) = &self.input.lock().unwrap_or_else(|e| e.into_inner()).handle {
            handle.check_held();
        }
    }

    fn tell_fn_anew(&self) {
        if let Some(handle) = &self.input.lock().unwrap_or_else(|e| e.into_inner()).handle {
            handle.tell_fn_anew();
        }
    }

    fn caps_lock(&self) -> bool {
        platform::raw_input::caps_lock_on()
    }

    fn idle(&self) -> Option<Duration> {
        platform::raw_input::idle()
    }

    fn read_fn_layer(
        &self,
        usb: (u16, u16),
        interface: FnInterface,
        answered: Answered,
    ) -> Option<Pending<FnLayer>> {
        platform::vendor_ask::ask_board(usb, interface.hid, interface.read, answered)
    }

    fn read_keys(
        &self,
        usb: (u16, u16),
        interface: FnInterface,
        answered: Answered,
    ) -> Option<Pending<KeySetup>> {
        platform::vendor_ask::ask_board(usb, interface.hid, interface.read_keys, answered)
    }

    fn read_maps(
        &self,
        usb: (u16, u16),
        interface: FnInterface,
        answered: Answered,
    ) -> Option<Pending<KeySetup>> {
        platform::vendor_ask::ask_board(usb, interface.hid, interface.read_maps, answered)
    }

    fn read_profile(
        &self,
        usb: (u16, u16),
        interface: FnInterface,
        answered: Answered,
    ) -> Option<Pending<u32>> {
        platform::vendor_ask::ask_board(usb, interface.hid, interface.read_profile, answered)
    }

    fn fine_timer(&self, on: bool) {
        *self.fine.lock().unwrap_or_else(|e| e.into_inner()) = on.then(FineTimer::begin);
    }

    fn tray(&self, model: TrayModel) {
        self.tray.set(model);
    }

    fn notify(&self, notice: Notice) {
        self.tray.notify(notice);
    }

    fn settings(&self, settings: &Settings) {
        if std::env::var_os(LOG_ENV).is_some() {
            return;
        }
        let level = level_filter(settings.log_level);
        if log::max_level() != level {
            log::info!("log level {level}");
            log::set_max_level(level);
        }
    }
}

fn level_filter(level: LogLevel) -> LevelFilter {
    match level {
        LogLevel::Error => LevelFilter::Error,
        LogLevel::Warn => LevelFilter::Warn,
        LogLevel::Info => LevelFilter::Info,
        LogLevel::Debug => LevelFilter::Debug,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_has_its_own_filter() {
        assert_eq!(level_filter(LogLevel::Error), LevelFilter::Error);
        assert_eq!(level_filter(LogLevel::Warn), LevelFilter::Warn);
        assert_eq!(level_filter(LogLevel::Info), LevelFilter::Info);
        assert_eq!(level_filter(LogLevel::Debug), LevelFilter::Debug);
    }

    #[test]
    fn a_registration_asked_for_before_the_window_exists_is_not_lost() {
        let host = SystemHost::new(TrayHandle::new());
        host.input_needs(KeyNeeds::ALL);
        host.input_needs(KeyNeeds::default());
        host.input_needs(KeyNeeds::ALL);
        assert_eq!(host.input.lock().unwrap().wanted, KeyNeeds::ALL);
        assert!(host.input.lock().unwrap().handle.is_none());
    }
}
