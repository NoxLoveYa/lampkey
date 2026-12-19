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

impl OpenGui for GuiLauncher {
    fn open(&self) -> io::Result<()> {
        let running_pid = {
            let mut slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
            if self.quitting.load(Ordering::SeqCst) {
                return Err(io::Error::other("led-setter is quitting"));
            }
            let running = match slot.as_mut() {
                Some(child) => child.try_wait()?.is_none().then(|| child.id()),
                None => None,
            };
            if running.is_none() {
                let child = Command::new(&self.exe).arg("--gui").spawn()?;
                log::info!("started GUI, pid {}", child.id());
                *slot = Some(child);
            }
            running
        };
        // Outside the lock: the window search and focus calls talk to another process.
        if let Some(pid) = running_pid {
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
    fn open_before_quit_tries_to_spawn() {
        let launcher = GuiLauncher::new(PathBuf::from("does-not-exist-led-setter.exe"));
        assert_eq!(launcher.open().unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
