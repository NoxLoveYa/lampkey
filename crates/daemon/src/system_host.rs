//! The engine's `Host` in the real process: Raw Input on the main thread, the tray, and the logger.

use std::sync::Mutex;

use led_core::{Settings, settings::LogLevel};
use log::LevelFilter;
use platform::{
    raw_input::RawInputHandle,
    timer::FineTimer,
    tray::{Notice, TrayHandle, TrayModel},
};

use crate::engine::Host;

/// The environment's log level, when set, wins over the setting (it is for debugging a run).
const LOG_ENV: &str = "LED_SETTER_LOG";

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
    wanted: bool,
}

impl SystemHost {
    pub fn new(tray: TrayHandle) -> Self {
        Self {
            tray,
            input: Mutex::default(),
            fine: Mutex::default(),
        }
    }

    /// Connects the Raw Input window. A registration the engine asked for earlier is made now.
    pub fn attach_input(&self, handle: RawInputHandle) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        if input.wanted {
            handle.set_registered(true);
        }
        input.handle = Some(handle);
    }
}

impl Host for SystemHost {
    fn input_registered(&self, on: bool) {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        input.wanted = on;
        log::debug!(
            "raw input {}",
            if on { "registered" } else { "unregistered" }
        );
        if let Some(handle) = &input.handle {
            handle.set_registered(on);
        }
    }

    fn session_locked(&self, locked: bool) {
        if let Some(handle) = &self.input.lock().unwrap_or_else(|e| e.into_inner()).handle {
            handle.set_locked(locked);
        }
    }

    fn check_held_keys(&self) {
        if let Some(handle) = &self.input.lock().unwrap_or_else(|e| e.into_inner()).handle {
            handle.check_held();
        }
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
        host.input_registered(true);
        host.input_registered(false);
        host.input_registered(true);
        assert!(host.input.lock().unwrap().wanted);
        assert!(host.input.lock().unwrap().handle.is_none());
    }
}
