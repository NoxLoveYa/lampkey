//! The window people see when they install or remove the app. Inno Setup does the work behind it: this exe carries its
//! setup and runs it silently. Without one it is the `uninstall.exe` in the folder of the app. The kit's README.md, "An
//! installer", says how an app uses it.

// No console window behind it in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::exit,
    sync::mpsc::{Sender, channel},
    thread,
};

use nuk_desktop::{
    single_instance::{self, Instance},
    window::focus_process_window,
};
use slint::ComponentHandle;
use windows_sys::Win32::{
    System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories},
    UI::HiDpi::GetDpiForSystem,
};

mod app;
mod args;
mod autostart;
mod daemon;
mod elevation;
mod engine;
mod icon;
mod installed;
mod private;
mod swap;
#[cfg(test)]
mod tests;
mod window;
mod words;

use args::Args;
use engine::{Failure, Job, News, Why};
use installed::Installed;
use window::{About, Ui};

slint::include_modules!();
nuk::glue!(SetupWindow);

/// What the program returns; docs/ARCHITECTURE.md lists them for scripts.
mod code {
    pub const DONE: i32 = 0;
    pub const FAILED: i32 = 1;
    /// Also `/DIR=`, which the old installer took.
    pub const UNKNOWN_ARGUMENT: i32 = 2;
    /// The window for this app is open already.
    pub const BUSY: i32 = 3;
    /// Removed, but some of the data is still there.
    pub const DATA_LEFT: i32 = 4;
    /// Started as administrator beside a normal user: nothing was done.
    pub const ELEVATED: i32 = 5;
}

fn main() {
    // What is loaded from here on comes from System32 only; build.rs says the same for what came before.
    // SAFETY: changes only where this process looks for libraries.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    let given: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let args = Args::read(given.clone()).unwrap_or_else(|unknown| {
        eprintln!("{unknown} is not an argument of this program");
        exit(code::UNKNOWN_ARGUMENT);
    });
    // Lampkey: before any path is read, and before anything is unpacked or started.
    if elevation::refused() {
        exit(refuse(&args, Why::Elevated, code::ELEVATED));
    }
    if args.dir {
        exit(refuse(&args, Why::DirArgument, code::UNKNOWN_ARGUMENT));
    }
    exit(run(given, args));
}

/// Nothing is done, and why is said: in the window, or on stderr and in the file of `/LOG=`. Lampkey: with
/// administrator rights nothing is written, as the path may lead anywhere by now.
fn refuse(args: &Args, why: Why, code: i32) -> i32 {
    let remove = args.remove || private::package().is_none();
    if !args.silent {
        let about = About {
            remove,
            refused: Some(why),
            ..Default::default()
        };
        if let Err(error) = show_refusal(about) {
            eprintln!("{error}");
        }
        return code;
    }
    let task = if remove {
        words::Task::Remove
    } else {
        words::Task::Install
    };
    let writes = why != Why::Elevated;
    let sentence = words::failed(task, &Failure { why, log: None }).text;
    eprintln!("{sentence}");
    if writes
        && let Some(log) = &args.log
        && let Err(error) = fs::write(log, format!("{sentence}\r\n"))
    {
        eprintln!("{error}");
    }
    code
}

fn run(given: Vec<String>, args: Args) -> i32 {
    // Lampkey: the copy that deletes what a silent run moved out of the folder of the app.
    if let Some(handle) = args.clean {
        private::keep(handle);
        args.moved.inspect(|handle| private::keep(*handle));
        private::delete_handed(handle);
        args.moved.inspect(|handle| private::delete_copy(*handle));
        return code::DONE;
    }
    let remove = args.remove || private::package().is_none();
    let installed = installed::find();
    // This exe, when it is in the folder that is to go, however that is written: with other capitals or a short name.
    let inside = installed.as_ref().and_then(|there| {
        let exe = env::current_exe().ok()?;
        let own = exe.canonicalize().ok()?;
        let folder = there.dir.canonicalize().ok()?;
        (own.parent() == Some(&folder)).then_some((exe, folder))
    });
    if !args.silent
        && let Some((exe, _)) = &inside
        && private::start_copy(exe, &given, None).is_ok()
    {
        return code::DONE;
    }
    let moved = args.moved;
    moved.inspect(|handle| private::keep(*handle));
    let code = if args.silent {
        // Lampkey: whoever started it waits for the exit code, so this program does the work itself.
        silent(remove, args, inside)
    } else if let Err(error) = open(remove, args, installed) {
        eprintln!("{error}");
        code::FAILED
    } else {
        code::DONE
    };
    moved.inspect(|handle| private::delete_copy(*handle));
    code
}

/// Lampkey: the other name of the exe is deleted once this program, which runs from it, has ended.
fn delete_later(out: &Path) {
    if let Err(error) = private::start_copy(out, [] as [&str; 0], Some(out)) {
        eprintln!("{} stays: {error}", out.display());
    }
}

/// Lampkey: `swap` could put no exe back at the path Windows lists. Nothing is removed, and it is said where the exe is:
/// on stderr and in the log, that of `/LOG=` or the one that is kept of a failure.
fn lost(exe: &Path, at: &Path, log: Option<&Path>) -> i32 {
    let sentence = format!(
        "Nothing was removed: {} could not be put back. It is now at {}",
        exe.display(),
        at.display()
    );
    eprintln!("{sentence}");
    let log = log.map_or_else(engine::kept_log, Path::to_owned);
    if let Err(error) = fs::write(log, format!("{sentence}\r\n")) {
        eprintln!("{error}");
    }
    code::FAILED
}

/// One window for an app, whether it installs or removes.
fn id() -> String {
    format!("{}.setup", app::APP_ID)
}

/// `inside`: the exe and the folder of the app, when this program runs from there.
fn silent(remove: bool, args: Args, inside: Option<(PathBuf, PathBuf)>) -> i32 {
    // Lampkey: before anything is touched.
    let Ok(Instance::First(_guard)) = single_instance::acquire(&id()) else {
        return code::BUSY;
    };
    // Lampkey: the exe of this program is in the folder that goes, and gets out of its way.
    let out = match inside.filter(|_| remove) {
        Some((exe, folder)) => match swap::swap(&exe, &folder) {
            Ok(out) => out,
            Err(at) => return lost(&exe, &at, args.log.as_deref()),
        },
        None => None,
    };
    let code = work(remove, args);
    if let Some(out) = out {
        delete_later(&out);
    }
    code
}

fn work(remove: bool, args: Args) -> i32 {
    let job = if remove {
        Job::Remove {
            delete_data: args.delete_data,
        }
    } else {
        // Lampkey: without /TASKS none is passed. Inno Setup keeps its tasks itself, and setup.iss then leaves
        // "start with Windows" as the app's own setting has it.
        Job::Install { tasks: args.tasks }
    };
    // Lampkey: looked up before. Afterwards the folder of the old name would take the place of one that is gone.
    let data = installed::data();
    match engine::run(&job, args.log.as_deref(), &mut |_| {}) {
        Ok(()) if remove && args.delete_data && data.iter().any(|f| installed::there(f)) => {
            code::DATA_LEFT
        }
        Ok(()) => code::DONE,
        Err(failure) => {
            eprintln!("{failure:?}");
            code::FAILED
        }
    }
}

fn open(
    remove: bool,
    args: Args,
    installed: Option<Installed>,
) -> Result<(), Box<dyn std::error::Error>> {
    let Instance::First(_guard) = single_instance::acquire_with_signal(&id(), || {
        focus_process_window(std::process::id());
    })?
    else {
        return Ok(()); // The one that is open comes to the front.
    };
    nuk::install_backend();
    let about = About {
        remove,
        installed,
        bytes: private::bytes(),
        tasks: args.tasks,
        data: installed::data(),
        delete_data: args.delete_data,
        refused: None,
    };
    let data = about.data.clone();
    let log = args.log;
    let work = move |job: Job, tell: Sender<News>| {
        let log = log.clone();
        thread::spawn(move || {
            // The window is there until the end is told.
            let mut say = |news| drop(tell.send(news));
            let end = engine::run(&job, log.as_deref(), &mut say);
            say(News::End(end));
        });
    };
    let ui = Ui::new(SetupWindow::new()?, about, Box::new(work));
    // Lampkey: the size of both folders.
    if remove && !data.is_empty() {
        let (tell, size) = channel();
        thread::spawn(move || {
            tell.send(
                data.iter()
                    .map(|folder| installed::size(folder))
                    .sum::<u64>(),
            )
        });
        ui.count_data(size);
    }
    show(&ui)
}

/// The page that says why nothing is done.
fn show_refusal(about: About) -> Result<(), Box<dyn std::error::Error>> {
    nuk::install_backend();
    show(&Ui::new(
        SetupWindow::new()?,
        about,
        Box::new(|_: Job, _: Sender<News>| {}),
    ))
}

/// Until the window is closed.
fn show(ui: &Ui) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: only reads.
    let dpi = unsafe { GetDpiForSystem() };
    set_icon(&ui.window, f64::from(dpi) / 96.0);
    let weak = ui.window.as_weak();
    ui.kit.on_window_event(move |event| {
        if let nuk::WindowEvent::ScaleFactorChanged { scale_factor, .. } = event
            && let Some(window) = weak.upgrade()
        {
            set_icon(&window, *scale_factor);
        }
    });
    ui.window.run()?;
    Ok(())
}

/// Made for this scale, so that it is sharp.
fn set_icon(window: &SetupWindow, scale: f64) {
    let setup = window.global::<Setup>();
    let size = f64::from(setup.get_icon_size()) * scale;
    setup.set_icon(icon::load(size.round() as u32));
}
