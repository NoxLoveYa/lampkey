//! Runs Inno Setup without its window and tells what it does.

use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{self, Child, Command},
    ptr, thread,
    time::Duration,
};

use windows_sys::Win32::{
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
            JobObjectBasicAccountingInformation, QueryInformationJobObject,
        },
        Threading::GetCurrentProcess,
    },
};

use crate::{
    app, daemon,
    installed::{self, Installed, SHARE_ALL},
    private::{self, PrivateDir, wide},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Prepare,
    /// The running app finishes its work.
    Wait,
    Copy,
    Finish,
    Remove,
    Data,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// The app did not end.
    Open,
    /// Another program holds this file.
    Held(String),
    /// A sentence of the app's own script.
    Said(String),
    NoRoom,
    /// Windows did not let the package start.
    Blocked(String),
    Stopped,
    /// There is nothing to remove.
    Missing,
    /// Lampkey: started as administrator beside a normal user.
    Elevated,
    /// Lampkey: started with `/DIR=`.
    DirArgument,
}

impl From<io::Error> for Why {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull => Self::NoRoom,
            _ => Self::Blocked(reason(&error)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub why: Why,
    pub log: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    Step(Step),
    /// From 0 to 1.
    Progress(f32),
    End(Result<(), Failure>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    Install {
        /// The switches that are on, for `/TASKS=`. Lampkey: without them none is passed.
        tasks: Option<String>,
    },
    Remove {
        delete_data: bool,
    },
}

/// Does the job on the thread of the caller. The log goes to `log`; without it, there is one only after a failure.
pub fn run(job: &Job, log: Option<&Path>, tell: &mut dyn FnMut(News)) -> Result<(), Failure> {
    tell(News::Step(Step::Prepare));
    let nothing = |why: Why| Failure { why, log: None };
    let dir = PrivateDir::new().map_err(|e| nothing(e.into()))?;
    let written = log.map_or_else(|| dir.join("log.txt"), Path::to_owned);
    let Err(why) = work(job, &dir, &written, tell) else {
        return Ok(());
    };
    let kept = if log.is_some() {
        written
    } else {
        let kept = kept_log();
        if fs::copy(&written, &kept).is_err() {
            return Err(nothing(why)); // It did not come as far as a log.
        }
        kept
    };
    Err(Failure {
        why,
        log: Some(kept),
    })
}

/// Where the log of a failure stays when none was asked for.
pub fn kept_log() -> PathBuf {
    env::temp_dir().join(format!("{} setup log.txt", app::APP_ID))
}

fn work(job: &Job, dir: &Path, log: &Path, tell: &mut dyn FnMut(News)) -> Result<(), Why> {
    let said = dir.join("said");
    File::create(&said)?;
    let (program, own) = match job {
        Job::Install { tasks } => {
            let program = dir.join("package.exe");
            fs::write(&program, private::package().ok_or(Why::Stopped)?)?;
            let own = tasks.as_ref().map(|tasks| format!("/TASKS={tasks}"));
            (program, own.unwrap_or_default())
        }
        Job::Remove { delete_data } => {
            let there = installed::find().ok_or(Why::Missing)?;
            let own = if *delete_data { "/DELETEDATA" } else { "" };
            (there.uninstaller, own.to_owned())
        }
    };
    let file = |name: &str, path: &Path| {
        let mut arg = OsString::from(name);
        arg.push(path);
        arg
    };
    let mut command = Command::new(program);
    // The uninstaller goes on in a copy of itself, and ends before that one has deleted everything.
    let tree = matches!(job, Job::Remove { .. })
        .then(Tree::join)
        .transpose()?;
    if tree.is_some() {
        // Lampkey: should this program be ended, the uninstaller starts the daemon itself (setup.iss). It tells by this,
        // and gives it the real temporary folder back.
        command.arg(format!("/WINDOWPID={}", process::id()));
        for name in ["TEMP", "TMP"] {
            if let Some(real) = env::var_os(name) {
                command.env(format!("SETUP_{name}"), real);
            }
        }
        // The uninstaller leaves that copy in its temporary folder: that is this one, which goes.
        command.env("TEMP", dir).env("TMP", dir);
    }
    let child = command
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .args([file("/LOG=", log), file("/WINDOWFILE=", &said)])
        .args(Some(own).filter(|own| !own.is_empty()))
        .current_dir(dir)
        .spawn()?;
    let (ended_well, why, start) = follow(child, tree, &said, tell)?;
    let done = match job {
        Job::Install { .. } => ended_well,
        // Its entry is what Windows lists.
        Job::Remove { .. } => installed::find().is_none(),
    };
    // Lampkey: only now, outside what was waited for.
    if let Some(exe) = start.filter(|exe| starts_again(job, done, exe))
        && let Err(error) = daemon::start_again(&exe)
    {
        eprintln!("{} was not started again: {error}", exe.display());
    }
    if done {
        return Ok(());
    }
    let no_room = match job {
        // Lampkey: an update stays where the app is, which may not be app.iss's folder.
        Job::Install { .. } => {
            let dir = installed::find().map(|there| there.dir);
            free(&dir.unwrap_or_else(|| app::folder(app::APP_DIR))) < private::bytes()
        }
        Job::Remove { .. } => false,
    };
    let other = if no_room { Why::NoRoom } else { Why::Stopped };
    Err(why.unwrap_or(other))
}

/// Lampkey: a `start` line counts only for a removal that failed, and only for the absolute path of an exe that is
/// there. An installation starts the daemon itself (setup.iss).
fn starts_again(job: &Job, done: bool, exe: &Path) -> bool {
    matches!(job, Job::Remove { .. })
        && !done
        && exe.is_absolute()
        && exe
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("exe"))
        && exe.is_file()
}

/// Tells what window.iss writes until the program has ended: whether it ended well, why not if it said so, and the exe
/// that is to be started again, if any.
fn follow(
    mut child: Child,
    tree: Option<Tree>,
    said: &Path,
    tell: &mut dyn FnMut(News),
) -> io::Result<(bool, Option<Why>, Option<PathBuf>)> {
    let mut said = fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .open(said)?;
    let mut why = None;
    let mut start = None;
    let mut rest = Vec::new();
    loop {
        // Asked first, so that the last lines are read after the end.
        let ended = child.try_wait()?;
        let all_ended = tree.as_ref().map_or(Ok(true), Tree::is_alone)?;
        said.read_to_end(&mut rest)?;
        while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = rest.drain(..=end).collect();
            match read(&String::from_utf8_lossy(&line[..end])) {
                Some(Line::News(news)) => tell(news),
                Some(Line::Why(sentence)) => why = Some(sentence),
                Some(Line::Start(exe)) => start = Some(exe),
                None => {}
            }
        }
        if let (Some(status), true) = (ended, all_ended) {
            return Ok((status.success(), why, start));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Debug, PartialEq)]
enum Line {
    News(News),
    Why(Why),
    /// Lampkey: `setup.iss` closed this exe for a removal that then failed.
    Start(PathBuf),
}

/// A line of window.iss.
fn read(line: &str) -> Option<Line> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let step = |step| Some(Line::News(News::Step(step)));
    match (word, rest) {
        ("step", "wait") => step(Step::Wait),
        ("step", "copy") => step(Step::Copy),
        ("step", "finish") => step(Step::Finish),
        ("step", "remove") => step(Step::Remove),
        ("step", "data") => step(Step::Data),
        ("progress", done) => {
            let done: u16 = done.parse().ok()?;
            let done = f32::from(done.min(1000)) / 1000.0;
            Some(Line::News(News::Progress(done)))
        }
        ("open", _) => Some(Line::Why(Why::Open)),
        ("held", file) => Some(Line::Why(Why::Held(file.into()))),
        ("say", sentence) => Some(Line::Why(Why::Said(sentence.into()))),
        ("start", exe) if !exe.is_empty() => Some(Line::Start(exe.into())),
        _ => None,
    }
}

/// A job of Windows with this program in it, and so everything it starts from then on.
struct Tree(OwnedHandle);

impl Tree {
    /// What is started is in the job from its first moment, and so is what it starts at once. Put there after its start,
    /// it would have time to start something that stays outside.
    fn join() -> io::Result<Self> {
        // SAFETY: a new job without a name; null stands for the usual rights.
        let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: new, and nothing else closes it.
        let job = unsafe { OwnedHandle::from_raw_handle(job) };
        // SAFETY: the job is open; the other handle stands for this process.
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(job))
    }

    /// Nothing but this program is left in it.
    fn is_alone(&self) -> io::Result<bool> {
        let mut about = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: fills the struct of the size given.
        let read = unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut about).cast(),
                size_of_val(&about) as u32,
                ptr::null_mut(),
            )
        };
        if read == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(about.ActiveProcesses <= 1)
    }
}

/// The room on the disk of a folder that may not exist yet.
fn free(folder: &Path) -> u64 {
    let mut free = u64::MAX;
    if let Some(there) = folder.ancestors().find(|folder| folder.is_dir()) {
        // SAFETY: the path ends in 0; only the first number is asked for.
        unsafe {
            GetDiskFreeSpaceExW(
                wide(there).as_ptr(),
                &mut free,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
    }
    free
}

/// The sentence of Windows without its number.
pub fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or("").to_owned()
}

/// The app that was just installed.
pub fn start(installed: &Installed) -> io::Result<()> {
    nuk_desktop::window::allow_any_foreground();
    Command::new(installed.exe())
        .current_dir(&installed.dir)
        .spawn()
        .map(drop)
}

/// Opens the folder of a file with the file selected.
pub fn show_file(file: &Path) -> io::Result<()> {
    // The explorer wants its quotes right there; a file name has none.
    let mut select = OsString::from("/select,\"");
    select.push(file);
    select.push("\"");
    Command::new(private::system_folder().join("explorer.exe"))
        .raw_arg(select)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    #[test]
    fn what_outlives_its_parent_is_waited_for() {
        // The window joins again when a removal is tried again: the job of the second time is inside the first.
        let _first = Tree::join().unwrap();
        let tree = Tree::join().unwrap();
        // cmd ends at once and leaves findstr behind, as the uninstaller leaves its copy. findstr reads until its input
        // closes, so it ends when the test says so.
        let mut cmd = Command::new("cmd")
            .args(["/c", "start", "/b", "findstr", "x"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // Taken first: waiting would close it.
        let release = cmd.stdin.take();
        cmd.wait().unwrap();
        assert!(!tree.is_alone().unwrap());
        drop(release);
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while !tree.is_alone().unwrap() {
            assert!(std::time::Instant::now() < until, "it never ends");
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn only_a_failed_removal_starts_an_exe_that_is_there() {
        let exe = env::current_exe().unwrap();
        let remove = Job::Remove { delete_data: false };
        assert!(starts_again(&remove, false, &exe));
        assert!(!starts_again(&remove, true, &exe), "it did not fail");
        let install = Job::Install { tasks: None };
        assert!(!starts_again(&install, false, &exe), "no removal");
        // Without its drive the path is of this exe still, but not absolute.
        let rooted: PathBuf = exe.components().skip(1).collect();
        let text = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        for wrong in [rooted, text, exe.with_file_name("none.exe")] {
            assert!(!starts_again(&remove, false, &wrong), "{wrong:?}");
        }
    }

    #[test]
    fn the_lines_of_the_script_are_read() {
        let news = |news| Some(Line::News(news));
        let held = Why::Held(r"C:\My app\a b.dll".into());
        assert_eq!(read("step wait"), news(News::Step(Step::Wait)));
        assert_eq!(read("progress 250"), news(News::Progress(0.25)));
        assert_eq!(read("progress 9000"), news(News::Progress(1.0)));
        assert_eq!(read(r"held C:\My app\a b.dll"), Some(Line::Why(held)));
        let exe = PathBuf::from(r"C:\My app\lampkey.exe");
        assert_eq!(read(r"start C:\My app\lampkey.exe"), Some(Line::Start(exe)));
        for unknown in ["", "step", "step x", "progress", "start", r"kept C:\x"] {
            assert_eq!(read(unknown), None, "{unknown}");
        }
    }
}
