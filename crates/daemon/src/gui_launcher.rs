//! Starts the GUI process, or raises it when it already runs.

use std::{
    io,
    path::PathBuf,
    process::{Child, Command},
    sync::Mutex,
};

/// What the IPC server and the tray need from the launcher.
pub trait OpenGui {
    fn open(&self) -> io::Result<()>;
}

pub struct GuiLauncher {
    exe: PathBuf,
    child: Mutex<Option<Child>>,
}

impl GuiLauncher {
    pub fn new(exe: PathBuf) -> Self {
        Self {
            exe,
            child: Mutex::new(None),
        }
    }
}

impl OpenGui for GuiLauncher {
    fn open(&self) -> io::Result<()> {
        let mut slot = self.child.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(child) = slot.as_mut()
            && child.try_wait()?.is_none()
        {
            platform::window::focus_process_window(child.id());
            return Ok(());
        }
        let child = Command::new(&self.exe).arg("--gui").spawn()?;
        log::info!("started GUI, pid {}", child.id());
        *slot = Some(child);
        Ok(())
    }
}
