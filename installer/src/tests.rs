//! The window without a screen: what the keys and buttons do, and a picture of every page. The pictures go to the folder
//! in `SETUP_SHOTS`; without it none is written.

use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, sync::mpsc::Sender};

use nuk::testing::{advance, press, press_with, set_scale, settle, shot};
use slint::{ComponentHandle as _, platform::Key};

use crate::{
    Frame, Page, Setup, SetupWindow, Tokens,
    app::{APP_NAME, APP_VERSION, OLD_APP_EXE},
    args::Args,
    code,
    engine::{Failure, Job, News, Step, Why},
    icon,
    installed::Installed,
    lost, refuse,
    window::{About, Ui},
    words::{self, Task},
};

/// An empty folder of one test, removed at its end.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(test: &str) -> Self {
        let name = format!("lampkey-setup-{test}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Removes a junction as the junction it is.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The jobs the window asked for, and where their news go.
type Jobs = Rc<RefCell<Vec<(Job, Sender<News>)>>>;

fn open(about: About) -> (Rc<Ui>, Jobs) {
    let window = nuk::testing::open(SetupWindow::new, 560, 420);
    let jobs = Jobs::default();
    let asked = jobs.clone();
    let ui = Ui::new(
        window,
        about,
        Box::new(move |job, tell| asked.borrow_mut().push((job, tell))),
    );
    settle();
    (ui, jobs)
}

fn version(version: &str) -> About {
    About {
        installed: Some(Installed {
            version: version.into(),
            ..Default::default()
        }),
        bytes: 45 << 20,
        ..Default::default()
    }
}

fn with_data() -> About {
    About {
        remove: true,
        // Lampkey: its two folders.
        data: vec![
            r"C:\Users\me\AppData\Roaming\lampkey".into(),
            r"C:\Users\me\AppData\Local\lampkey".into(),
        ],
        ..version(APP_VERSION)
    }
}

fn page(ui: &Ui) -> Page {
    ui.window.global::<Setup>().get_screen().page
}

fn tell(jobs: &Jobs, news: News) {
    jobs.borrow().last().unwrap().1.send(news).unwrap();
    settle();
}

fn failure(why: Why) -> News {
    News::End(Err(Failure {
        why,
        log: Some(r"C:\log.txt".into()),
    }))
}

fn removes(delete_data: bool) -> Job {
    Job::Remove { delete_data }
}

fn installs(tasks: &str) -> Job {
    Job::Install {
        tasks: Some(tasks.into()),
    }
}

#[test]
fn enter_installs_and_nothing_closes_the_window_meanwhile() {
    let (ui, jobs) = open(About::default());
    let says = || ui.window.global::<Setup>().get_screen().text;
    // The switch is after the button, around the bar.
    press_with(Key::Shift, Key::Tab);
    press(" ");
    press(Key::Tab);
    press(Key::Return);
    assert_eq!(jobs.borrow()[0].0, installs("autostart"));
    assert_eq!(page(&ui), Page::Work);

    tell(&jobs, News::Step(Step::Copy));
    press(Key::Return);
    assert_eq!(says(), "");
    press(Key::Escape);
    assert_ne!(says(), "");
    assert!(ui.window.window().is_visible());
    assert_eq!(jobs.borrow().len(), 1);

    tell(&jobs, News::End(Ok(())));
    assert_eq!(page(&ui), Page::Done);
    press(Key::Escape);
    assert!(!ui.window.window().is_visible());
}

#[test]
fn enter_tries_again_after_a_failure() {
    let (ui, jobs) = open(version("0.9"));
    press(Key::Return);
    tell(&jobs, failure(Why::Open));
    assert_eq!(page(&ui), Page::Failed);
    press(Key::Return);
    assert_eq!(page(&ui), Page::Work);
    assert_eq!(jobs.borrow().len(), 2);
}

// Lampkey: an installation that failed is tried again by Enter; one that was refused must not be.
#[test]
fn a_refused_start_only_closes() {
    for why in [Why::Elevated, Why::DirArgument] {
        let (ui, jobs) = open(About {
            refused: Some(why),
            ..Default::default()
        });
        assert_eq!(page(&ui), Page::Failed);
        press(Key::Return);
        assert!(!ui.window.window().is_visible());
        assert!(jobs.borrow().is_empty());
    }
}

// Lampkey: /TASKS= rewrites the autostart entry, so an update passes it only for a choice somebody made.
#[test]
fn an_update_passes_the_switch_only_when_it_was_chosen() {
    let kept = Job::Install { tasks: None };
    let (_ui, jobs) = open(version("0.9"));
    press(Key::Return);
    assert_eq!(jobs.borrow()[0].0, kept);

    let (_ui, jobs) = open(version("0.9"));
    press_with(Key::Shift, Key::Tab);
    press(" ");
    press(Key::Tab);
    press(Key::Return);
    assert_eq!(jobs.borrow()[0].0, installs("autostart"));

    // From the command line.
    let (_ui, jobs) = open(About {
        tasks: Some(String::new()),
        ..version("0.9")
    });
    press(Key::Return);
    assert_eq!(jobs.borrow()[0].0, installs(""));
}

// Lampkey: what is run as administrator writes to no path that was given to it.
#[test]
fn a_refusal_with_administrator_rights_writes_no_log() {
    let scratch = Scratch::new("refusal");
    let log = scratch.0.join("log.txt");
    let args = Args {
        silent: true,
        log: Some(log.clone()),
        ..Default::default()
    };
    assert_eq!(refuse(&args, Why::Elevated, code::ELEVATED), code::ELEVATED);
    assert!(!log.exists());
    refuse(&args, Why::DirArgument, code::UNKNOWN_ARGUMENT);
    assert!(log.exists());
}

#[test]
fn an_exe_that_could_not_be_put_back_fails_and_is_named_in_the_log() {
    let scratch = Scratch::new("lost");
    let log = scratch.0.join("log.txt");
    let code = lost(
        r"C:\app\uninstall.exe".as_ref(),
        r"C:\temp\out.exe".as_ref(),
        Some(&log),
    );
    assert_eq!(code, code::FAILED);
    assert!(
        fs::read_to_string(&log)
            .unwrap()
            .contains(r"C:\temp\out.exe")
    );
}

#[test]
fn data_goes_only_when_it_is_chosen() {
    let (ui, jobs) = open(with_data());
    press(Key::Return);
    assert_eq!(jobs.borrow()[0].0, removes(false));
    tell(&jobs, failure(Why::Stopped));
    // To the cards, and to the other one.
    let (ui, jobs) = {
        drop(ui);
        open(with_data())
    };
    press_with(Key::Shift, Key::Tab);
    press_with(Key::Shift, Key::Tab);
    press(Key::RightArrow);
    press(" ");
    let setup = ui.window.global::<Setup>();
    assert_eq!(setup.get_screen().main, "Remove and delete");
    setup.invoke_main();
    assert_eq!(jobs.borrow()[0].0, removes(true));
    // Without data there is nothing to delete, whatever the arguments say.
    let (_ui, jobs) = open(About {
        remove: true,
        delete_data: true,
        ..Default::default()
    });
    press(Key::Return);
    assert_eq!(jobs.borrow()[0].0, removes(false));
}

/// A size the icon has no frame of is a larger frame scaled down: not a smaller one scaled up, and no more see-through.
#[test]
fn the_icon_is_scaled_down_well() {
    // Red, green and blue as far as they are seen, then how far.
    let pixels = |size: usize| -> Vec<[f32; 4]> {
        let image = icon::load(size as u32)
            .to_rgba8()
            .expect("the exe has an icon");
        let seen = |p: &slint::Rgba8Pixel| {
            let [r, g, b, a] = [p.r, p.g, p.b, p.a].map(f32::from);
            [r * a / 255.0, g * a / 255.0, b * a / 255.0, a]
        };
        image.as_slice().iter().map(seen).collect()
    };
    // 150 px is no step of the icons of Windows, so it has no frame of its own.
    let (large, small) = (256, 150);
    let (from, got) = (pixels(large), pixels(small));
    // Each pixel of the average of the 256 px frame: 256 parts of the large one lie on 150 of the small one.
    let overlap = |of: usize, part: usize| {
        ((of + 1) * large).min((part + 1) * small) - (of * large).max(part * small)
    };
    let parts = |of: usize| of * large / small..((of + 1) * large).div_ceil(small);
    let mut off = 0.0;
    for (at, pixel) in got.iter().enumerate() {
        let (x, y) = (at % small, at / small);
        for (channel, value) in pixel.iter().enumerate() {
            let mut sum = 0.0;
            for v in parts(y) {
                for u in parts(x) {
                    sum += from[v * large + u][channel] * (overlap(x, u) * overlap(y, v)) as f32;
                }
            }
            off += (value - sum / (large * large) as f32).abs();
        }
    }
    let off = off / (got.len() * 4) as f32;
    assert!(
        off < 1.0,
        "{off} of 255 away from the 256 px frame, on average"
    );
}

/// Every page as it can be, in both themes. The long ones have the longest words there may be.
#[test]
fn pictures() {
    let Some(dir) = std::env::var_os("SETUP_SHOTS").map(PathBuf::from) else {
        return;
    };
    let on_page = |name: &str, about: About, news: &[News]| {
        let (ui, jobs) = open(about);
        ui.window.global::<Setup>().set_icon(icon::load(64));
        ui.window.global::<Frame>().set_custom(true);
        if !news.is_empty() {
            press(Key::Return);
        }
        for news in news {
            tell(&jobs, news.clone());
        }
        both(&ui, &dir, name);
        ui
    };
    let new = || About {
        bytes: 45 << 20,
        ..Default::default()
    };
    on_page("1-install", new(), &[]);
    on_page("1-update", version("1.3.2"), &[]);
    // Lampkey: an update from a release with the old name.
    let old = dir.join("old-name");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join(OLD_APP_EXE), "").unwrap();
    let mut about = version("1.0.0");
    about.installed.as_mut().unwrap().dir = old;
    on_page("1-update-old-name", about, &[]);
    on_page("1-again", version(APP_VERSION), &[]);
    let at = |step| News::Step(step);
    let ui = on_page("2-waiting", version("1.3.2"), &[at(Step::Wait)]);
    advance(500); // The bar is on its way.
    both(&ui, &dir, "2-waiting");
    let copying = [at(Step::Copy), News::Progress(0.62)];
    let ui = on_page("2-installing", new(), &copying);
    press(Key::Escape);
    both(&ui, &dir, "2-stays");
    on_page("3-done", new(), &[News::End(Ok(()))]);
    let held = Why::Held(r"C:\x\THIRD-PARTY.txt".into());
    on_page("4-failed", version("1.3.2"), &[failure(held)]);
    let ui = on_page("5-remove", with_data(), &[]);
    let (tell_size, size) = std::sync::mpsc::channel();
    ui.count_data(size);
    tell_size.send(312 << 20).unwrap();
    settle();
    both(&ui, &dir, "5-remove");
    ui.window.global::<Setup>().invoke_chosen(1);
    both(&ui, &dir, "5-remove-delete");
    let plain = || About {
        remove: true,
        ..Default::default()
    };
    on_page("5-remove-no-data", plain(), &[]);
    on_page("5-removing", plain(), &[at(Step::Remove)]);
    on_page("6-removed", plain(), &[News::End(Ok(()))]);
    let ui = on_page("6-removed-data", with_data(), &[News::End(Ok(()))]);
    let data = with_data().data;
    let setup = ui.window.global::<Setup>();
    setup.set_screen(words::removed(&data, false));
    both(&ui, &dir, "6-removed-data");

    let long = "Northwind Lighting Designer Professional";
    let window = {
        let (ui, _) = open(version("1.3.2"));
        ui.window.clone_strong() // Without what refreshes its words.
    };
    let there = Installed {
        version: "12.10.3-beta.4".into(),
        ..Default::default()
    };
    let setup = window.global::<Setup>();
    let named = |mut screen: crate::Screen| {
        for text in [
            &mut screen.title,
            &mut screen.text,
            &mut screen.main,
            &mut screen.note,
        ] {
            *text = text.replace(APP_NAME, long).into();
        }
        screen
    };
    set_scale(1.5);
    setup.set_icon(icon::load(96));
    setup.set_screen(named(words::install(Some(&there), true, 0)));
    shot(&dir, "7-long-install-150");
    setup.set_screen(named(words::installed(Task::Update)));
    shot(&dir, "7-long-done-150");
    let log = Some("x".into());
    let why = Why::Held("LICENSE-HankenGrotesk-OFL.txt".into());
    setup.set_screen(named(words::failed(Task::Update, &Failure { why, log })));
    shot(&dir, "7-long-failed-150");
    let why = Why::Said("The drivers of the lamps are being updated by Windows at the moment, and the setup can not go on before that is done. Restart the PC, then start this setup again.".into());
    let log = Some("x".into());
    setup.set_screen(named(words::failed(Task::Update, &Failure { why, log })));
    shot(&dir, "7-longer-failed-150");
}

// Lampkey: a picture drawn half a pixel off has its border on the left and above, and none on the other two sides.
// 64 px at 100 % to 200 %.
#[test]
fn the_icon_is_whole() {
    for size in [64, 80, 96, 112, 128] {
        let pixels = icon::load(size).to_rgba8().expect("the exe has an icon");
        let at = |x: u32, y: u32| pixels.as_slice()[(y * size + x) as usize];
        let last = size - 1;
        // The straight part of each side, from the outside in: the corners are round, and the keys further in.
        for along in size / 4..size * 3 / 4 {
            for deep in 0..4 {
                let left = at(deep, along);
                assert_eq!(left, at(last - deep, along), "right side at {size} px");
                assert_eq!(left, at(along, deep), "top side at {size} px");
                assert_eq!(left, at(along, last - deep), "bottom side at {size} px");
            }
        }
    }
}

fn both(ui: &Ui, dir: &std::path::Path, name: &str) {
    for (theme, dark) in [("dark", true), ("light", false)] {
        ui.window.global::<Tokens>().set_dark(dark);
        shot(dir, &format!("{name}-{theme}"));
    }
}
