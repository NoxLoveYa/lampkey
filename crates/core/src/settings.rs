//! The Settings screen's fields. "Start on login" is not here: it is the autostart Run key (`platform`).

use serde::{Deserialize, Serialize};

use crate::color::Rgb;

/// Frame rates a profile or the cap may use.
pub const FPS_CHOICES: [u8; 3] = [15, 30, 60];

/// Minutes without a key after which the keyboards dim or go dark. 0: never.
pub const IDLE_CHOICES: [u8; 8] = [0, 1, 2, 5, 10, 15, 30, 60];

/// How the light goes and comes when the keyboards sleep and wake. It comes back the way it went, but for `Key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SleepEffect {
    /// Every key at once.
    #[default]
    Fade,
    /// Goes from the edges to the center.
    Center,
    /// Goes from the top row to the bottom one.
    TopDown,
    /// Goes everywhere at once, and comes back from the key that was pressed.
    Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnExit {
    /// Hand the keyboard back to its own lighting.
    #[default]
    Restore,
    /// Leave the last frame on the keyboard.
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
}

/// Stored in `settings.json`; changed with `Request::SetSettings`. A missing field takes its default,
/// so a file from an older build still loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Highest frame rate of any profile: one of [`FPS_CHOICES`].
    pub fps_cap: u8,
    /// Global brightness, 0.0 to 1.0, multiplied with the profile's.
    pub brightness: f32,
    /// Stop animating while the session is locked or the display is off.
    pub pause_when_locked: bool,
    pub on_exit: OnExit,
    pub check_sdk_updates: bool,
    /// The tray no longer shows a notification when a keyboard needs its vendor SDK (its menu item stays).
    pub dont_ask_sdk_install: bool,
    pub log_level: LogLevel,
    pub theme: Theme,
    /// While `Fn` is held, the keys with a function on its layer light up.
    pub fn_layer: bool,
    /// The Caps Lock key is lit while Caps Lock is on.
    pub caps_light: bool,
    /// What it is lit in.
    pub caps_color: Rgb,
    /// The keys that the keyboard's key lock turned off are shown.
    pub lock_light: bool,
    /// In what: black is no light.
    pub lock_color: Rgb,
    /// The key of a profile blinks when the keyboard takes that profile.
    pub profile_light: bool,
    /// The keyboards sleep when no key was pressed for a while: they go dim, then dark.
    pub sleep: bool,
    /// Minutes without a key until the light goes dim: one of [`IDLE_CHOICES`].
    pub dim_after: u8,
    /// Minutes without a key until the light goes out: one of [`IDLE_CHOICES`].
    pub off_after: u8,
    pub sleep_effect: SleepEffect,
    /// The mouse brings the light back too, and keeps it, as a key does.
    pub wake_mouse: bool,
    /// The display brings it back when it turns on.
    pub wake_screen: bool,
    /// Unlocking the session does.
    pub wake_unlock: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fps_cap: 30,
            brightness: 1.0,
            pause_when_locked: true,
            on_exit: OnExit::Restore,
            check_sdk_updates: true,
            dont_ask_sdk_install: false,
            log_level: LogLevel::Info,
            theme: Theme::Dark,
            fn_layer: false,
            caps_light: false,
            caps_color: Rgb::new(0xff, 0x2a, 0x2a),
            lock_light: false,
            lock_color: Rgb::BLACK,
            profile_light: false,
            sleep: false,
            dim_after: 5,
            off_after: 10,
            sleep_effect: SleepEffect::Fade,
            wake_mouse: false,
            wake_screen: false,
            wake_unlock: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SettingsError {
    #[error("fps cap {0} is not one of 15, 30, 60")]
    FpsCap(u8),
    #[error("brightness {0} must be between 0 and 1")]
    Brightness(f32),
    #[error("{0} minutes is not one of the idle times")]
    Idle(u8),
}

impl Settings {
    /// `onto` with the fields in which `self` differs from `before`.
    pub fn changed_since(&self, before: &Self, onto: &Self) -> Self {
        macro_rules! merged {
            ($($field:ident),*) => {
                Self { $($field: if self.$field != before.$field { self.$field } else { onto.$field }),* }
            };
        }
        merged!(
            fps_cap,
            brightness,
            pause_when_locked,
            on_exit,
            check_sdk_updates,
            dont_ask_sdk_install,
            log_level,
            theme,
            fn_layer,
            caps_light,
            caps_color,
            lock_light,
            lock_color,
            profile_light,
            sleep,
            dim_after,
            off_after,
            sleep_effect,
            wake_mouse,
            wake_screen,
            wake_unlock
        )
    }

    pub fn validate(&self) -> Result<(), SettingsError> {
        if !FPS_CHOICES.contains(&self.fps_cap) {
            return Err(SettingsError::FpsCap(self.fps_cap));
        }
        if !(0.0..=1.0).contains(&self.brightness) {
            return Err(SettingsError::Brightness(self.brightness));
        }
        for minutes in [self.dim_after, self.off_after] {
            if !IDLE_CHOICES.contains(&minutes) {
                return Err(SettingsError::Idle(minutes));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_roundtrip() {
        let s = Settings::default();
        assert_eq!(s.validate(), Ok(()));
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        assert!(json.contains(r#""on_exit":"restore""#) && json.contains(r#""theme":"dark""#));
        assert!(json.contains(r#""log_level":"info""#));
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"fps_cap":60,"theme":"light"}"#).unwrap();
        assert_eq!(s.fps_cap, 60);
        assert_eq!(s.theme, Theme::Light);
        assert_eq!(s.brightness, 1.0);
        assert!(s.pause_when_locked);
        assert!(!s.dont_ask_sdk_install, "a file from before M3 asks again");
        assert_eq!(
            (s.wake_mouse, s.wake_screen, s.wake_unlock),
            (false, false, true)
        );
        assert!(serde_json::from_str::<Settings>(r#"{"theme":"neon"}"#).is_err());
    }

    #[test]
    fn validation_failures() {
        let bad = |f: &dyn Fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            s.validate()
        };
        for fps in [0, 17, 144] {
            assert_eq!(bad(&|s| s.fps_cap = fps), Err(SettingsError::FpsCap(fps)));
        }
        for fps in FPS_CHOICES {
            assert_eq!(bad(&|s| s.fps_cap = fps), Ok(()));
        }
        assert!(matches!(
            bad(&|s| s.brightness = 1.01),
            Err(SettingsError::Brightness(_))
        ));
        assert!(matches!(
            bad(&|s| s.brightness = f32::NAN),
            Err(SettingsError::Brightness(_))
        ));
        assert_eq!(bad(&|s| s.brightness = 0.0), Ok(()));
        assert_eq!(bad(&|s| s.off_after = 7), Err(SettingsError::Idle(7)));
        assert_eq!(bad(&|s| s.dim_after = 5), Ok(()));
    }
}
