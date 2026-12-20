//! Where led-setter keeps its files (architecture section 7).

use std::path::{Path, PathBuf};

const APP_DIR: &str = "led-setter";

/// Roaming config dir (settings, profiles) and local data dir (SDKs, catalog cache, logs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    config: PathBuf,
    local: PathBuf,
}

impl Paths {
    /// `%APPDATA%\led-setter` and `%LOCALAPPDATA%\led-setter` on Windows. `None` if the OS gives no home.
    pub fn discover() -> Option<Self> {
        Some(Self::from_bases(
            &dirs::config_dir()?,
            &dirs::data_local_dir()?,
        ))
    }

    pub fn from_bases(config_base: &Path, local_base: &Path) -> Self {
        Self {
            config: config_base.join(APP_DIR),
            local: local_base.join(APP_DIR),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    /// Layout choices remembered per board.
    pub fn devices_file(&self) -> PathBuf {
        self.config.join("devices.json")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.config.join("profiles")
    }

    pub fn providers_dir(&self) -> PathBuf {
        self.local.join("providers")
    }

    pub fn catalog_dir(&self) -> PathBuf {
        self.local.join("catalog")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.local.join("logs")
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
        assert_eq!(p.providers_dir(), loc.join("providers"));
        assert_eq!(p.catalog_dir(), loc.join("catalog"));
        assert_eq!(p.logs_dir(), loc.join("logs"));
    }

    #[test]
    fn discover_uses_the_os_dirs() {
        let p = Paths::discover().expect("test host has a home dir");
        assert!(p.logs_dir().ends_with(Path::new("led-setter").join("logs")));
    }
}
