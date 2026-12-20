//! Starts the GUI process, or raises it when it already runs.

use std::{
    io,
    path::PathBuf,
    process::{Child, Command},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// What the IPC server and the tray need from the launcher.
pub trait OpenGui {
    fn open(&self) -> io::Result<()>;
}

pub struct GuiLauncher {
    exe: PathBuf,
    child: Mutex<Option<Child>>,
    quitting: AtomicBool,
}

impl GuiLauncher {
    pub fn new(exe: PathBuf) -> Self {
        Self {
            exe,
            child: Mutex::new(None),
            quitting: AtomicBool::new(false),
        }
    }

    /// From now on `open` fails, so a request that races with Quit can not start a GUI the daemon then orphans.
    pub fn begin_quit(&self) {
        // Under the lock, so no `open` is between its check and its spawn.
        let _slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
        self.quitting.store(true, Ordering::SeqCst);
    }
}

/// The GUI's command line (without the exe): `--gui`, plus `--install <provider>` to open on that SDK's consent
/// dialog. `None` for a provider id the GUI would refuse (plain names only, as in `app`'s `cli`).
pub fn gui_args(install: Option<&str>) -> Option<Vec<String>> {
    let mut args = vec!["--gui".to_owned()];
    if let Some(provider) = install {
        let plain = !provider.is_empty()
            && provider.len() <= 64
            && provider
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !plain {
            return None;
        }
        args.push("--install".to_owned());
        args.push(provider.to_owned());
    }
    Some(args)
}

impl GuiLauncher {
    /// Starts the GUI with `args` unless one runs; returns the pid of the one that does.
    fn start(&self, args: &[String]) -> io::Result<Option<u32>> {
        let mut slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if self.quitting.load(Ordering::SeqCst) {
            return Err(io::Error::other("led-setter is quitting"));
        }
        let running = match slot.as_mut() {
            Some(child) => child.try_wait()?.is_none().then(|| child.id()),
            None => None,
        };
        if running.is_none() {
            let child = Command::new(&self.exe).args(args).spawn()?;
            log::info!("started GUI {args:?}, pid {}", child.id());
            *slot = Some(child);
        }
        Ok(running)
    }

    /// The tray's "Install <vendor> support…": a new GUI opens on the consent dialog for `provider`. A GUI that
    /// already runs is told with `tell_running` (it sends `Event::OpenInstall`) and brought forward; it answers
    /// whether anyone heard.
    pub fn open_install(
        &self,
        provider: &str,
        tell_running: impl FnOnce() -> bool,
    ) -> io::Result<()> {
        let args = gui_args(Some(provider)).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("bad provider id {provider:?}"),
            )
        })?;
        if let Some(pid) = self.start(&args)? {
            // Outside the lock: the engine and the window calls talk to other threads and processes.
            if !tell_running() {
                log::debug!("the GUI is open but not listening yet, so it only comes forward");
            }
            platform::window::focus_process_window(pid);
        }
        Ok(())
    }
}

impl OpenGui for GuiLauncher {
    fn open(&self) -> io::Result<()> {
        let args = gui_args(None).expect("no provider id to refuse");
        if let Some(pid) = self.start(&args)? {
            // Outside the lock: the window search and focus calls talk to another process.
            platform::window::focus_process_window(pid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_fails_once_quitting_and_does_not_spawn() {
        // A spawn of this path would fail with NotFound instead.
        let launcher = GuiLauncher::new(PathBuf::from("does-not-exist-led-setter.exe"));
        launcher.begin_quit();
        let err = launcher.open().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert!(err.to_string().contains("quitting"), "{err}");
    }

    #[test]
    fn install_adds_the_provider_to_the_gui_command_line() {
        assert_eq!(gui_args(None).unwrap(), ["--gui"]);
        assert_eq!(
            gui_args(Some("wooting-rgb")).unwrap(),
            ["--gui", "--install", "wooting-rgb"]
        );
        for bad in ["", "a b", "../x", "a\"b", &"x".repeat(65)] {
            assert_eq!(gui_args(Some(bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn a_bad_provider_id_starts_nothing() {
        let launcher = GuiLauncher::new(PathBuf::from("does-not-exist-led-setter.exe"));
        // A spawn of this path would fail with NotFound instead.
        let err = launcher.open_install("a b", || true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn install_before_quit_tries_to_spawn_and_tells_nobody() {
        let launcher = GuiLauncher::new(PathBuf::from("does-not-exist-led-setter.exe"));
        let err = launcher
            .open_install("wooting-rgb", || panic!("no GUI runs"))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn open_before_quit_tries_to_spawn() {
        let launcher = GuiLauncher::new(PathBuf::from("does-not-exist-led-setter.exe"));
        assert_eq!(launcher.open().unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
