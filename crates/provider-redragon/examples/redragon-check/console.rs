//! Questions and answers in the console window.

use std::io::{self, Write};

use windows_sys::Win32::System::Console::{
    ENABLE_EXTENDED_FLAGS, ENABLE_QUICK_EDIT_MODE, FlushConsoleInputBuffer, GetConsoleMode,
    GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode,
};

/// Off while the check runs: a click into the window would otherwise freeze the program while it holds the keys.
pub fn quick_edit(on: bool) {
    // SAFETY: the standard input handle of this process, and a live local for the mode. Failing changes nothing.
    unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0;
        if GetConsoleMode(input, &mut mode) != 0 {
            let quick = if on { ENABLE_QUICK_EDIT_MODE } else { 0 };
            SetConsoleMode(
                input,
                (mode & !ENABLE_QUICK_EDIT_MODE) | ENABLE_EXTENDED_FLAGS | quick,
            );
        }
    }
}

/// One typed line, trimmed and in lower case; `None` when there is nothing to read from. Keys pressed before the
/// question are dropped, so they cannot answer it.
pub fn line() -> Option<String> {
    // SAFETY: as above.
    unsafe { FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE)) };
    let _ = io::stdout().flush();
    let mut text = String::new();
    match io::stdin().read_line(&mut text) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(text.trim().to_ascii_lowercase()),
    }
}

/// Asks until the answer is y or n.
pub fn yes_no(question: &str) -> Option<bool> {
    loop {
        println!("{question} (y/n)");
        match line()?.as_str() {
            "y" | "yes" => return Some(true),
            "n" | "no" => return Some(false),
            _ => println!("Please type y or n, then press Enter."),
        }
    }
}
