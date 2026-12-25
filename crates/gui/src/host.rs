//! What the GUI asks of the OS beyond its window: file dialogs for profile import and export, opening the data
//! folder, and the start-on-login switch. Behind a trait so tests (and the off-screen screenshots) never open a
//! dialog or touch the registry.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::{ReadYours, Yours, worker};

pub trait Host {
    /// A profile file to import; `None` when the user cancels.
    fn pick_open(&self) -> Option<PathBuf>;
    /// Where to write a profile file, with `file_name` suggested; `None` when the user cancels.
    fn pick_save(&self, file_name: &str) -> Option<PathBuf>;
    fn open_folder(&self, dir: &Path) -> io::Result<()>;
    /// The folder with settings and profiles (`%APPDATA%\led-setter`), when the OS tells.
    fn data_dir(&self) -> Option<PathBuf>;
    /// Where the preset files of "Yours" live (`%APPDATA%\led-setter\presets`, per instance).
    fn presets_dir(&self) -> Option<PathBuf>;
    /// Reads the presets folder. The real app does it on a thread of its own and hands the result to
    /// [`crate::app::App::presets_read`] on the UI thread; a host that reads at once gives it back.
    fn read_presets(&self, _round: u64, read: ReadYours) -> Option<Yours> {
        Some(read())
    }
    /// Puts `text` on the clipboard.
    fn copy_text(&self, text: &str) -> io::Result<()>;
    /// Shows `file` in its folder, chosen.
    fn show_file(&self, file: &Path) -> io::Result<()>;
    /// Opens an https link in the browser.
    fn open_url(&self, url: &str) -> io::Result<()>;
    /// Whether the app starts at login; `None` when it can't be told here.
    fn autostart(&self) -> Option<bool>;
    fn set_autostart(&self, on: bool) -> io::Result<()>;
    /// The OS asks for no animation (Windows "Show animations in Windows" off): the GUI's durations become 0.
    fn reduced_motion(&self) -> bool {
        false
    }
    /// Milliseconds on a steady clock: what moves in the window and the pace of the calibration sliders. A test sets
    /// its own.
    fn monotonic_ms(&self) -> u64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64
    }
}

/// The real thing. Windows only for now, like the rest of the GUI.
pub struct Native;

/// A safe file name for a profile: letters, digits, space, `-` and `_`, else `_`.
pub fn export_file_name(profile_name: &str) -> String {
    let stem: String = profile_name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = if stem.trim_matches(['_', ' ']).is_empty() {
        "look"
    } else {
        stem.trim()
    };
    format!("{stem}.json")
}

impl Host for Native {
    fn pick_open(&self) -> Option<PathBuf> {
        win::file_dialog(None)
    }

    fn pick_save(&self, file_name: &str) -> Option<PathBuf> {
        win::file_dialog(Some(file_name))
    }

    fn open_folder(&self, dir: &Path) -> io::Result<()> {
        win::open_folder(dir)
    }

    fn data_dir(&self) -> Option<PathBuf> {
        platform::paths::Paths::discover()?
            .settings_file()
            .parent()
            .map(Path::to_path_buf)
    }

    fn presets_dir(&self) -> Option<PathBuf> {
        Some(platform::paths::Paths::discover()?.presets_dir())
    }

    fn read_presets(&self, round: u64, read: ReadYours) -> Option<Yours> {
        (worker::thread("preset-files"))(Box::new(move || {
            let yours = read();
            crate::on_app(move |app| app.presets_read(round, yours));
        }));
        None
    }

    fn copy_text(&self, text: &str) -> io::Result<()> {
        win::copy_text(text)
    }

    fn show_file(&self, file: &Path) -> io::Result<()> {
        win::show_file(file)
    }

    fn open_url(&self, url: &str) -> io::Result<()> {
        platform::url::open(url)
    }

    fn autostart(&self) -> Option<bool> {
        let exe = std::env::current_exe().ok()?;
        platform::autostart::entry(&exe).ok()?.is_enabled().ok()
    }

    fn set_autostart(&self, on: bool) -> io::Result<()> {
        platform::autostart::entry(&std::env::current_exe()?)?.set_enabled(on)
    }

    fn reduced_motion(&self) -> bool {
        win::reduced_motion()
    }
}

#[cfg(windows)]
mod win {
    use std::{
        ffi::OsString,
        io, mem,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::{Path, PathBuf},
        ptr,
    };

    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    };
    use windows_sys::Win32::UI::{
        Controls::Dialogs::{
            GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
            OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        },
        Input::KeyboardAndMouse::GetActiveWindow,
        Shell::ShellExecuteW,
        WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL, SystemParametersInfoW},
    };

    /// "Show animations in Windows" is off. An answer the OS refuses to give counts as on.
    pub fn reduced_motion() -> bool {
        let mut animations: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL (an i32) through the pointer, which outlives the call.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&raw mut animations).cast(),
                0,
            )
        };
        ok != 0 && animations == 0
    }

    /// MAX_PATH is too short for deep folders; the dialog writes the chosen path here.
    const PATH_CHARS: usize = 1024;

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain([0]).collect()
    }

    /// Open dialog (`save_as: None`) or save dialog (`Some(suggested name)`) for `.json` files.
    pub fn file_dialog(save_as: Option<&str>) -> Option<PathBuf> {
        // "name\0pattern\0" pairs, ended by a second NUL.
        let filter: Vec<u16> = "Look files (*.json)\0*.json\0All files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let ext = wide("json");
        let mut file = vec![0u16; PATH_CHARS];
        if let Some(name) = save_as {
            let name = wide(name);
            let n = name.len().min(PATH_CHARS - 1);
            file[..n].copy_from_slice(&name[..n]);
        }
        // SAFETY: an all-zero OPENFILENAMEW is the documented starting state; every pointer set below points into
        // a buffer that outlives the call.
        let mut ofn: OPENFILENAMEW = unsafe { mem::zeroed() };
        ofn.lStructSize = mem::size_of::<OPENFILENAMEW>() as u32;
        // Owned by the GUI window (the thread's active one: the click that opened the dialog was in it), so the
        // dialog stays on top of it and the window cannot be used behind it.
        // SAFETY: no arguments; returns null when the thread has no active window.
        ofn.hwndOwner = unsafe { GetActiveWindow() };
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = PATH_CHARS as u32;
        ofn.lpstrDefExt = ext.as_ptr();
        ofn.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save_as.is_some() {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            };
        // SAFETY: `ofn` is fully initialised above and lives through the call.
        let ok = unsafe {
            if save_as.is_some() {
                GetSaveFileNameW(&mut ofn)
            } else {
                GetOpenFileNameW(&mut ofn)
            }
        };
        if ok == 0 {
            return None; // cancelled (or an error with nothing to say to the user)
        }
        let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
        Some(PathBuf::from(OsString::from_wide(&file[..len])))
    }

    /// Closes the clipboard again, also after an error.
    struct Clipboard;

    impl Clipboard {
        /// Another program can hold it for a moment: a few tries, well under what a click may take.
        fn open() -> io::Result<Self> {
            for attempt in 0.. {
                // The window owns what is put there. Without an owner `EmptyClipboard` makes `SetClipboardData` fail.
                // SAFETY: both take no pointers; `GetActiveWindow` is null when the thread has no active window.
                if unsafe { OpenClipboard(GetActiveWindow()) } != 0 {
                    return Ok(Self);
                }
                if attempt == 8 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(io::Error::last_os_error())
        }
    }

    impl Drop for Clipboard {
        fn drop(&mut self) {
            // SAFETY: this thread opened it.
            unsafe { CloseClipboard() };
        }
    }

    pub fn copy_text(text: &str) -> io::Result<()> {
        // Programs on Windows expect their own line ends.
        let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let text = wide(lines);
        let _open = Clipboard::open()?;
        // SAFETY: the block is as large as `text`, it is written between lock and unlock, and it belongs to the
        // clipboard once `SetClipboardData` took it; until then it is freed here.
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(io::Error::last_os_error());
            }
            let block = GlobalAlloc(GMEM_MOVEABLE, mem::size_of_val(&text[..]));
            if block.is_null() {
                return Err(io::Error::last_os_error());
            }
            let to = GlobalLock(block).cast::<u16>();
            if !to.is_null() {
                ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
                GlobalUnlock(block);
                if !SetClipboardData(u32::from(CF_UNICODETEXT), block).is_null() {
                    return Ok(());
                }
            }
            let error = io::Error::last_os_error();
            GlobalFree(block);
            Err(error)
        }
    }

    pub fn show_file(file: &Path) -> io::Result<()> {
        use std::os::windows::process::CommandExt;

        if !file.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        // Explorer reads its own command line: the quotes go around the path alone.
        let mut select = OsString::from("/select,\"");
        select.push(file);
        select.push("\"");
        std::process::Command::new("explorer.exe")
            .raw_arg(select)
            .spawn()
            .map(drop)
    }

    pub fn open_folder(dir: &Path) -> io::Result<()> {
        let (verb, dir) = (wide("open"), wide(dir));
        // SAFETY: both strings are NUL-terminated and outlive the call.
        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                verb.as_ptr(),
                dir.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // Values above 32 mean success.
        if result as usize > 32 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

#[cfg(not(windows))]
mod win {
    use std::{
        io,
        path::{Path, PathBuf},
    };

    pub fn file_dialog(_: Option<&str>) -> Option<PathBuf> {
        None
    }

    pub fn copy_text(_: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn show_file(_: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn open_folder(_: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn reduced_motion() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_names_are_safe_file_names() {
        assert_eq!(export_file_name("Gaming"), "Gaming.json");
        assert_eq!(export_file_name("Night / Work: 2"), "Night _ Work_ 2.json");
        assert_eq!(export_file_name("  "), "look.json");
        assert_eq!(export_file_name("???"), "look.json");
        assert_eq!(export_file_name("Ünï-cødé"), "Ünï-cødé.json");
        assert_eq!(export_file_name("a\\b\"c"), "a_b_c.json");
    }
}
