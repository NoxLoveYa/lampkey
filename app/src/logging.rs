//! File logging (architecture section 7): `logs\daemon.log` or `logs\gui.log`, level `info`, `LED_SETTER_LOG=debug`
//! to change. A log over 1 MB is renamed `.old` at start (one generation). Panics are written to the log.

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    str::FromStr,
};

use platform::paths::Paths;
use simplelog::{ConfigBuilder, LevelFilter, ThreadLogMode, WriteLogger};

const MAX_LOG_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy)]
pub enum LogFile {
    Daemon,
    Gui,
}

impl LogFile {
    fn name(self) -> &'static str {
        match self {
            LogFile::Daemon => "daemon.log",
            LogFile::Gui => "gui.log",
        }
    }
}

/// Start logging. Never fails the app: with no log file there is simply no log.
/// `rotate` is false for a second launch, which must not move the running daemon's open log.
pub fn init(file: LogFile, rotate: bool) {
    let Some(paths) = Paths::discover() else {
        return;
    };
    let path = paths.logs_dir().join(file.name());
    let Ok(file) = open(&path, rotate) else {
        return;
    };

    let level = std::env::var("LED_SETTER_LOG")
        .ok()
        .and_then(|v| LevelFilter::from_str(&v).ok())
        .unwrap_or(LevelFilter::Info);
    let config = ConfigBuilder::new()
        .set_time_format_rfc3339()
        .set_thread_level(LevelFilter::Error)
        .set_thread_mode(ThreadLogMode::Names)
        .build();
    // The writer lets everything through; the max level decides, so the daemon can change it when the log level
    // setting does (log::set_max_level).
    if WriteLogger::init(LevelFilter::Trace, config, file).is_err() {
        return;
    }
    log::set_max_level(level);
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
        log::logger().flush();
    }));
}

fn open(path: &Path, rotate: bool) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if rotate {
        rotate_if_large(path, MAX_LOG_BYTES)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// Moves `path` to `path.old` (replacing an older one) when it is larger than `max_bytes`.
fn rotate_if_large(path: &Path, max_bytes: u64) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(meta) if meta.len() > max_bytes => {
            let mut old: PathBuf = path.into();
            old.as_mut_os_string().push(".old");
            fs::rename(path, old)
        }
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_log_stays() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("daemon.log");
        fs::write(&log, [b'x'; 10]).unwrap();
        rotate_if_large(&log, 10).unwrap();
        assert!(log.exists());
        assert!(!dir.path().join("daemon.log.old").exists());
    }

    #[test]
    fn large_log_becomes_old_and_replaces_the_previous_old() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("daemon.log");
        let old = dir.path().join("daemon.log.old");
        fs::write(&old, "older").unwrap();
        fs::write(&log, [b'x'; 11]).unwrap();
        rotate_if_large(&log, 10).unwrap();
        assert!(!log.exists());
        assert_eq!(fs::read(&old).unwrap().len(), 11);
    }

    #[test]
    fn missing_log_is_fine() {
        let dir = tempfile::tempdir().unwrap();
        rotate_if_large(&dir.path().join("none.log"), 10).unwrap();
    }

    #[test]
    fn open_creates_the_folder_and_appends() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("logs").join("gui.log");
        drop(open(&log, true).unwrap());
        assert!(log.exists());
    }
}
