//! `redragon-check.txt`: a line per fact, made of `name=value` fields and written the moment it is known. A new run
//! adds to the file and starts with a `run` line. A slot can have more than one `slot` line: the last one counts.
//! Nothing that names the user or this computer goes in.

use std::{
    env,
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use windows_sys::{
    Wdk::System::SystemServices::RtlGetVersion, Win32::System::SystemInformation::OSVERSIONINFOW,
};

const NAME: &str = "redragon-check.txt";

pub struct Log(Option<(File, PathBuf)>);

impl Log {
    /// Next to the exe, or in the temp folder when that cannot be written.
    pub fn open() -> Log {
        let beside = env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        let found = beside
            .into_iter()
            .chain([env::temp_dir()])
            .find_map(|folder| {
                let path = folder.join(NAME);
                let file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .ok()?;
                Some((file, path))
            });
        Log(found)
    }

    pub fn line(&mut self, line: impl AsRef<str>) {
        if let Some((file, _)) = &mut self.0 {
            // A full disk must not end the check: the screen still shows everything that matters.
            let _ = file.write_all(format!("{}\r\n", line.as_ref()).as_bytes());
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.0.as_ref().map(|(_, path)| path.as_path())
    }
}

/// `10.0.26100`. `GetVersionEx` would report 6.2 to a program without a manifest; this call does not.
pub fn windows_build() -> String {
    // SAFETY: all-zero is a valid value, and the size field tells the call how much it may write.
    unsafe {
        let mut info: OSVERSIONINFOW = std::mem::zeroed();
        info.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&mut info);
        format!(
            "{}.{}.{}",
            info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
        )
    }
}
