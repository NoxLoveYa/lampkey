//! Where led-setter keeps its files (architecture section 7).

use std::path::{Path, PathBuf};

const APP_DIR: &str = "led-setter";

/// Roaming config dir (settings, profiles) and local data dir (SDKs, catalog cache, logs).
///
/// With an instance label (`LED_SETTER_INSTANCE`, see `instance`) the state a running daemon writes (settings,
/// `devices.json`, profiles, logs) lives in `led-setter-<label>` dirs, so a build under test never touches the
/// main instance's files. SDKs and the catalog cache are not state of an instance and stay shared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    config: PathBuf,
    local: PathBuf,
    /// Config and local dirs of this instance's state: the same as above without a label.
    state_config: PathBuf,
    state_local: PathBuf,
}

impl Paths {
    /// `%APPDATA%\led-setter` and `%LOCALAPPDATA%\led-setter` on Windows. `None` if the OS gives no home.
    pub fn discover() -> Option<Self> {
        Some(Self::from_bases_labeled(
            &dirs::config_dir()?,
            &dirs::data_local_dir()?,
            crate::instance::label().as_deref(),
        ))
    }

    pub fn from_bases(config_base: &Path, local_base: &Path) -> Self {
        Self::from_bases_labeled(config_base, local_base, None)
    }

    pub fn from_bases_labeled(config_base: &Path, local_base: &Path, label: Option<&str>) -> Self {
        let state_dir = match label {
            Some(label) => format!("{APP_DIR}-{label}"),
            None => APP_DIR.to_owned(),
        };
        Self {
            config: config_base.join(APP_DIR),
            local: local_base.join(APP_DIR),
            state_config: config_base.join(&state_dir),
            state_local: local_base.join(state_dir),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.state_config.join("settings.json")
    }

    /// Layout choices remembered per board.
    pub fn devices_file(&self) -> PathBuf {
        self.state_config.join("devices.json")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.state_config.join("profiles")
    }

    /// "Yours" in the Presets view: the preset files the GUI saves.
    pub fn presets_dir(&self) -> PathBuf {
        self.state_config.join("presets")
    }

    pub fn providers_dir(&self) -> PathBuf {
        self.local.join("providers")
    }

    pub fn catalog_dir(&self) -> PathBuf {
        self.local.join("catalog")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.state_local.join("logs")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_architecture_doc() {
        let p = Paths::from_bases(Path::new("cfg"), Path::new("loc"));
        let cfg = Path::new("cfg").join("led-setter");
        let loc = Path::new("loc").join("led-setter");
        assert_eq!(p.settings_file(), cfg.join("settings.json"));
        assert_eq!(p.devices_file(), cfg.join("devices.json"));
        assert_eq!(p.profiles_dir(), cfg.join("profiles"));
        assert_eq!(p.presets_dir(), cfg.join("presets"));
        assert_eq!(p.providers_dir(), loc.join("providers"));
        assert_eq!(p.catalog_dir(), loc.join("catalog"));
        assert_eq!(p.logs_dir(), loc.join("logs"));
    }

    #[test]
    fn an_instance_label_moves_the_state_but_not_the_sdks() {
        let plain = Paths::from_bases(Path::new("cfg"), Path::new("loc"));
        let dev = Paths::from_bases_labeled(Path::new("cfg"), Path::new("loc"), Some("m1it"));
        assert_ne!(dev.devices_file(), plain.devices_file());
        assert_ne!(dev.settings_file(), plain.settings_file());
        assert_ne!(dev.profiles_dir(), plain.profiles_dir());
        assert_ne!(dev.presets_dir(), plain.presets_dir());
        assert_ne!(dev.logs_dir(), plain.logs_dir());
        assert_eq!(
            dev.devices_file(),
            Path::new("cfg")
                .join("led-setter-m1it")
                .join("devices.json")
        );
        assert_eq!(
            dev.logs_dir(),
            Path::new("loc").join("led-setter-m1it").join("logs")
        );
        assert_eq!(dev.providers_dir(), plain.providers_dir());
        assert_eq!(dev.catalog_dir(), plain.catalog_dir());
    }

    #[test]
    fn discover_uses_the_os_dirs() {
        let p = Paths::discover().expect("test host has a home dir");
        assert!(p.logs_dir().ends_with(Path::new("led-setter").join("logs")));
    }
}
