//! Where led-setter keeps its files (architecture section 7).

use std::path::{Path, PathBuf};

const APP_DIR: &str = "led-setter";

/// Roaming config dir (settings, profiles) and local data dir (SDKs, catalog cache, logs).
///
/// With an instance label (`LED_SETTER_INSTANCE`, see `instance`) the state a running daemon writes (settings,
/// `devices.json`, profiles, logs) lives in `led-setter-<label>` dirs, so a build under test never touches the
/// main instance's files. SDKs and the catalog cache are not state of an instance and stay shared.
///
/// `LED_SETTER_SDK_DIR=<dir>` (a test aid, like the label) moves exactly those two: `providers_dir` becomes
/// `<dir>\providers` and `catalog_dir` becomes `<dir>\catalog`, so a run can start as a user with no SDK installed
/// without touching the real one. It is independent of the label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    config: PathBuf,
    local: PathBuf,
    /// Config and local dirs of this instance's state: the same as above without a label.
    state_config: PathBuf,
    state_local: PathBuf,
    /// Where `providers` and `catalog` live: `local` unless `SDK_DIR_ENV` says otherwise.
    sdk: PathBuf,
}

/// Debug aid, see [`Paths`].
pub const SDK_DIR_ENV: &str = "LED_SETTER_SDK_DIR";

impl Paths {
    /// `%APPDATA%\led-setter` and `%LOCALAPPDATA%\led-setter` on Windows. `None` if the OS gives no home.
    pub fn discover() -> Option<Self> {
        let paths = Self::from_bases_labeled(
            &dirs::config_dir()?,
            &dirs::data_local_dir()?,
            crate::instance::label().as_deref(),
        );
        Some(
            match std::env::var_os(SDK_DIR_ENV).filter(|v| !v.is_empty()) {
                Some(dir) => paths.with_sdk_dir(dir.into()),
                None => paths,
            },
        )
    }

    /// `providers_dir` and `catalog_dir` under `dir` instead of the local data dir.
    pub fn with_sdk_dir(mut self, dir: PathBuf) -> Self {
        self.sdk = dir;
        self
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
            sdk: local_base.join(APP_DIR),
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

    /// The user's own switch files (yours/<slug>), per instance like the profiles.
    pub fn switches_dir(&self) -> PathBuf {
        self.state_config.join("switches")
    }

    /// The online switch list the GUI last fetched, per instance (a cache, so it lives in the local dir).
    pub fn switches_cache_file(&self) -> PathBuf {
        self.state_local.join("switches").join("index.json")
    }

    /// "Yours" in the Presets view: the preset files the GUI saves.
    pub fn presets_dir(&self) -> PathBuf {
        self.state_config.join("presets")
    }

    /// The online presets cache: `index.json` and `files\<sha256>.json`. Shared by instances, like the SDKs.
    pub fn online_presets_dir(&self) -> PathBuf {
        self.local.join("presets")
    }

    pub fn providers_dir(&self) -> PathBuf {
        self.sdk.join("providers")
    }

    pub fn catalog_dir(&self) -> PathBuf {
        self.sdk.join("catalog")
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
        assert_eq!(p.switches_dir(), cfg.join("switches"));
        assert_eq!(
            p.switches_cache_file(),
            loc.join("switches").join("index.json")
        );
        assert_eq!(p.presets_dir(), cfg.join("presets"));
        assert_eq!(p.providers_dir(), loc.join("providers"));
        assert_eq!(p.catalog_dir(), loc.join("catalog"));
        assert_eq!(p.online_presets_dir(), loc.join("presets"));
        assert_eq!(p.logs_dir(), loc.join("logs"));
    }

    #[test]
    fn an_instance_label_moves_the_state_but_not_the_sdks() {
        let plain = Paths::from_bases(Path::new("cfg"), Path::new("loc"));
        let dev = Paths::from_bases_labeled(Path::new("cfg"), Path::new("loc"), Some("m1it"));
        assert_ne!(dev.devices_file(), plain.devices_file());
        assert_ne!(dev.settings_file(), plain.settings_file());
        assert_ne!(dev.profiles_dir(), plain.profiles_dir());
        assert_ne!(dev.switches_dir(), plain.switches_dir());
        assert_ne!(dev.switches_cache_file(), plain.switches_cache_file());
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
    fn the_sdk_dir_moves_only_providers_and_catalog() {
        let plain = Paths::from_bases_labeled(Path::new("cfg"), Path::new("loc"), Some("t"));
        let moved = plain.clone().with_sdk_dir(PathBuf::from("sdk"));
        assert_eq!(moved.providers_dir(), Path::new("sdk").join("providers"));
        assert_eq!(moved.catalog_dir(), Path::new("sdk").join("catalog"));
        assert_eq!(moved.settings_file(), plain.settings_file());
        assert_eq!(moved.logs_dir(), plain.logs_dir());
    }

    #[test]
    fn discover_uses_the_os_dirs() {
        let p = Paths::discover().expect("test host has a home dir");
        assert!(p.logs_dir().ends_with(Path::new("led-setter").join("logs")));
    }
}
