//! The update of the app: the dot, the group "Lampkey" of Settings, the way back and the bug report.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fs,
    io::Cursor,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

use catalog::{FetchError, Response, Transport};
use gui::{
    Screen, UpdatePhase, UpdateUi,
    update::{Env, Msg, release::RELEASES, report::Sent, store::Store},
};
use minisign::{KeyAlgorithm, KeyPair};
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, platform::Key};

use crate::support::{
    StubHost, daemon::Ctx, error, go, press_key, resize, settle, shell, shot_both,
};

const DAY: u64 = 24 * 60 * 60;

struct Files(HashMap<String, Vec<u8>>);

impl Transport for Files {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        let bytes = self.0.get(url).cloned().ok_or(FetchError::NotFound)?;
        Ok(Response {
            content_length: Some(bytes.len() as u64),
            body: Box::new(Cursor::new(bytes)),
        })
    }
}

/// The releases `versions`, the last one the newest, and the key they are signed with.
fn releases(versions: &[&str]) -> (Files, String) {
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let mut files = HashMap::new();
    for version in versions {
        let setup = vec![b'x'; 226_000];
        let hash: String = (Sha256::digest(&setup).iter())
            .map(|b| format!("{b:02x}"))
            .collect();
        let name = format!("lampkey-{version}-windows-x64-setup.exe");
        let sums = format!("{hash}  {name}\n");
        let signature = minisign::sign(Some(&pair.pk), &pair.sk, sums.as_bytes(), None, None);
        let signature = signature.unwrap().into_string();
        for folder in ["latest/download".to_owned(), format!("download/v{version}")] {
            let mut put = |name: &str, bytes: Vec<u8>| {
                files.insert(format!("{RELEASES}/{folder}/{name}"), bytes);
            };
            put("SHA256SUMS", sums.clone().into_bytes());
            put("SHA256SUMS.minisig", signature.clone().into_bytes());
            put(&name, setup.clone());
        }
    }
    (Files(files), pair.pk.to_base64())
}

type Jobs = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

/// A PC with an installed Lampkey; each [`Pc::start`] is a start of the app.
struct Pc {
    host: Rc<StubHost>,
    files: Arc<Files>,
    key: Option<String>,
    installed: bool,
    oldest: &'static str,
    now: u64,
    /// What the installer was run with, and what it answers.
    ran: Arc<Mutex<Vec<PathBuf>>>,
    code: i32,
    /// What the relay answers. `None`: there is none.
    relay: Option<Sent>,
    reports: Arc<Mutex<Vec<String>>>,
}

struct Run {
    c: Ctx,
    jobs: Jobs,
    posted: Arc<Mutex<Vec<Msg>>>,
}

impl Pc {
    fn new(versions: &[&str]) -> Self {
        let (files, key) = releases(versions);
        Self {
            host: Rc::default(),
            files: Arc::new(files),
            key: Some(key),
            installed: true,
            oldest: "0.0.0",
            now: 100 * DAY,
            ran: Arc::default(),
            code: 0,
            relay: None,
            reports: Arc::default(),
        }
    }

    fn updates(&self) -> PathBuf {
        self.host.dir.path().join("updates")
    }

    fn start(&self, version: &str) -> Run {
        let c = Ctx::with_host(self.host.clone());
        let jobs = Jobs::default();
        let posted: Arc<Mutex<Vec<Msg>>> = Arc::default();
        let (queue, box_, ran) = (jobs.clone(), posted.clone(), self.ran.clone());
        let (code, now) = (self.code, self.now);
        let last_edit = self.host.dir.path().join("data/presets/last-edit.json");
        c.app.enable_update(Env {
            store: Arc::new(Store::new(self.updates())),
            transport: self.files.clone(),
            key: self.key.clone(),
            version: version.into(),
            oldest: self.oldest.into(),
            installed: self.installed,
            // The daemon writes the last edit only now.
            settled: Box::new(move || fs::write(&last_edit, b"the last edit").is_ok()),
            run: Arc::new(move |setup, _| {
                ran.lock().unwrap().push(setup.to_owned());
                Ok(code)
            }),
            send: self.relay.map(|answer| {
                let reports = self.reports.clone();
                Arc::new(move |json: &str| {
                    reports.lock().unwrap().push(json.to_owned());
                    answer
                }) as gui::update::SendReport
            }),
            post: Arc::new(move |msg| box_.lock().unwrap().push(msg)),
            spawn: Box::new(move |job| queue.borrow_mut().push_back(job)),
            now: Box::new(move || now),
        });
        c.fake.borrow_mut().devices = crate::support::daemon::devices();
        c.pump();
        Run { c, jobs, posted }
    }
}

impl Run {
    fn ui(&self) -> UpdateUi<'_> {
        self.c.window.global()
    }

    /// Runs the job that waits and gives what it said.
    fn job(&self) -> Vec<Msg> {
        let job = self.jobs.borrow_mut().pop_front().expect("a job");
        job();
        std::mem::take(&mut *self.posted.lock().unwrap())
    }

    /// All jobs, and what they say, to the end.
    fn work(&self) {
        while !self.jobs.borrow().is_empty() {
            self.job()
                .into_iter()
                .for_each(|m| self.c.app.update_msg(m));
        }
        settle();
    }

    fn report(&self, kind: i32, words: &str) {
        self.ui().invoke_report_clicked();
        settle();
        assert!(self.ui().get_asking());
        self.ui().set_asking(false);
        self.ui().invoke_reported(kind, words.into());
    }
}

#[test]
fn the_app_updates_and_goes_back() {
    let pc = Pc::new(&["1.3.0", "1.4.0"]);
    let presets = pc.host.dir.path().join("data").join("presets");
    fs::create_dir_all(&presets).unwrap();
    fs::write(presets.join("mine.json"), b"my preset").unwrap();
    let preset_is_there = || assert_eq!(fs::read(presets.join("mine.json")).unwrap(), b"my preset");

    // ---- 1.3.0 hears of 1.4.0 ----
    let run = pc.start("1.3.0");
    let ui = run.ui();
    assert_eq!(ui.get_phase(), UpdatePhase::Current);
    assert!(!ui.get_dot());
    run.work();
    assert_eq!(ui.get_phase(), UpdatePhase::Available);
    assert!(ui.get_dot());
    shot_both("update-dot", &run.c.window);
    go(&run.c.window, Screen::Settings);
    settle();
    assert!(!ui.get_dot(), "seen");
    assert_eq!(ui.get_newest(), "1.4.0");
    shot_both("update-available", &run.c.window);

    // ---- It asks, and a no is a no ----
    ui.invoke_update_clicked();
    settle();
    assert!(ui.get_confirming());
    shot_both("update-confirm", &run.c.window);
    press_key(&run.c.window, Key::Escape);
    assert!(!ui.get_confirming());
    assert!(
        run.jobs.borrow().is_empty(),
        "nothing is downloaded without a yes"
    );
    ui.invoke_update_clicked();
    settle();
    press_key(&run.c.window, Key::Return);
    assert_eq!(ui.get_phase(), UpdatePhase::Working);
    let said = run.job();
    let half = said.len() / 2;
    for (i, msg) in said.into_iter().enumerate() {
        run.c.app.update_msg(msg);
        if i == half {
            assert_eq!(ui.get_stage(), "Downloading 1.4.0");
            shot_both("update-working", &run.c.window);
        }
    }
    assert_eq!(ui.get_stage(), "Installing 1.4.0");
    assert!(!ui.get_can_cancel());
    let copy = pc.updates().join("settings-before/presets/mine.json");
    assert_eq!(
        fs::read(&copy).unwrap(),
        b"my preset",
        "copied before the installer runs"
    );
    let last = copy.with_file_name("last-edit.json");
    assert_eq!(
        fs::read(last).unwrap(),
        b"the last edit",
        "and with it the last edit"
    );
    assert!(pc.ran.lock().unwrap().is_empty());
    run.work();
    let setup = pc.updates().join("lampkey-1.4.0-windows-x64-setup.exe");
    assert_eq!(*pc.ran.lock().unwrap(), [setup]);
    preset_is_there();
    drop(run);

    // ---- 1.4.0 ----
    let run = pc.start("1.4.0");
    let ui = run.ui();
    assert_eq!(
        shell(&run.c.window).get_toast_text(),
        "Lampkey is now 1.4.0"
    );
    assert_eq!(
        run.c.window.global::<gui::Nav>().get_screen(),
        Screen::Settings
    );
    assert_eq!(ui.get_phase(), UpdatePhase::Current);
    assert_eq!(
        (ui.get_previous().as_str(), ui.get_status().as_str()),
        ("1.3.0", "Up to date.")
    );
    shot_both("update-current", &run.c.window);
    ui.invoke_report_clicked();
    settle();
    ui.set_kind(0);
    ui.set_words("The light stops after the PC sleeps.".into());
    assert_ne!(ui.get_keyboard(), "None connected");
    shot_both("update-go-back", &run.c.window);
    resize(900, 600);
    shot_both("update-go-back-900x600", &run.c.window);
    resize(1100, 700);
    run.report(0, "The light stops after the PC sleeps.");
    let link = run.c.host.links.borrow().last().unwrap().clone();
    assert!(
        link.contains("1.4.0%2C%20went%20back%20to%201.3.0"),
        "{link}"
    );
    run.work();
    assert_eq!(pc.ran.lock().unwrap().len(), 2);
    drop(run);

    // ---- 1.3.0 again ----
    let run = pc.start("1.3.0");
    let ui = run.ui();
    assert_eq!(shell(&run.c.window).get_toast_text(), "Back on 1.3.0");
    assert_eq!(ui.get_phase(), UpdatePhase::Skipped);
    assert_eq!(ui.get_newest(), "1.4.0");
    assert!(!ui.get_dot());
    preset_is_there();
    shot_both("update-skipped", &run.c.window);
    ui.invoke_update_clicked();
    assert!(ui.get_confirming(), "again asks too");
}

#[test]
fn past_the_oldest_way_back_there_is_only_the_report() {
    let mut pc = Pc::new(&["1.4.0", "1.5.0"]);
    drop(pc.start("1.4.0"));
    pc.oldest = "1.5.0";
    let run = pc.start("1.5.0");
    go(&run.c.window, Screen::Settings);
    run.work();
    let ui = run.ui();
    assert_eq!(ui.get_previous(), "", "no way back to 1.4.0");
    shot_both("update-no-way-back", &run.c.window);
    ui.invoke_report_clicked();
    settle();
    shot_both("update-report", &run.c.window);
    run.report(2, "It crashes.");
    assert_eq!(run.c.host.links.borrow().len(), 1);
    assert_eq!(ui.get_phase(), UpdatePhase::Current);
    assert!(run.jobs.borrow().is_empty(), "nothing is installed");
}

#[test]
fn a_failed_installation_is_told_and_changes_nothing() {
    let mut pc = Pc::new(&["1.3.0", "1.4.0"]);
    pc.code = 1;
    let run = pc.start("1.3.0");
    run.work();
    run.ui().invoke_confirmed();
    run.work();
    assert_eq!(
        error(&run.c.window),
        "Couldn't install 1.4.0. Lampkey is as it was before."
    );
    assert_eq!(run.ui().get_phase(), UpdatePhase::Available);
    assert!(!pc.updates().join("reopen").exists());
    drop(run);

    // The installer closed the app, failed and started the same version again.
    pc.code = 0;
    let run = pc.start("1.3.0");
    run.ui().invoke_confirmed();
    run.work();
    drop(run);
    let run = pc.start("1.3.0");
    assert!(error(&run.c.window).starts_with("Couldn't install 1.4.0."));
}

#[test]
fn a_cancelled_download_installs_nothing() {
    let pc = Pc::new(&["1.4.0"]);
    let run = pc.start("1.3.0");
    run.work();
    run.ui().invoke_confirmed();
    run.ui().invoke_cancel_clicked();
    assert_eq!(run.ui().get_phase(), UpdatePhase::Available);
    run.work();
    assert!(pc.ran.lock().unwrap().is_empty());
    assert_eq!(error(&run.c.window), "");
}

#[test]
fn without_the_copy_of_the_settings_nothing_is_installed() {
    let pc = Pc::new(&["1.4.0"]);
    fs::create_dir_all(pc.host.dir.path().join("data")).unwrap();
    let run = pc.start("1.3.0");
    run.work();
    // A file in the place of the folder.
    fs::write(pc.updates().join("settings-new"), b"").unwrap();
    run.ui().invoke_confirmed();
    run.work();
    assert!(pc.ran.lock().unwrap().is_empty());
    assert!(error(&run.c.window).starts_with("Couldn't copy your looks"));
    assert_eq!(run.ui().get_phase(), UpdatePhase::Available);
}

#[test]
fn it_looks_once_a_day_and_only_when_it_may() {
    let mut pc = Pc::new(&["1.3.0"]);
    let run = pc.start("1.3.0");
    assert_eq!(run.jobs.borrow().len(), 1);
    run.work();
    drop(run);
    assert!(pc.start("1.3.0").jobs.borrow().is_empty());
    pc.now += DAY;
    assert_eq!(pc.start("1.3.0").jobs.borrow().len(), 1);
    pc.now += DAY;
    pc.key = None;
    let run = pc.start("1.3.0");
    assert!(run.jobs.borrow().is_empty(), "no key, nothing to trust");
    assert_eq!(run.ui().get_phase(), UpdatePhase::Current);
}

#[test]
fn a_portable_copy_opens_the_page_of_the_release() {
    let mut pc = Pc::new(&["1.4.0"]);
    pc.installed = false;
    let run = pc.start("1.3.0");
    run.work();
    assert!(run.ui().get_dot());
    run.ui().invoke_update_clicked();
    let link = format!("{RELEASES}/tag/v1.4.0");
    assert_eq!(*run.c.host.links.borrow(), [link]);
    assert!(!run.ui().get_confirming() && run.jobs.borrow().is_empty());
}

#[test]
fn a_report_goes_out_from_the_app_and_then_it_goes_back() {
    let mut pc = Pc::new(&["1.3.0", "1.4.0"]);
    drop(pc.start("1.3.0"));
    pc.relay = Some(Sent::Posted);
    let run = pc.start("1.4.0");
    go(&run.c.window, Screen::Settings);
    run.work();
    run.ui().invoke_report_clicked();
    settle();
    shot_both("update-report-direct", &run.c.window);
    run.report(0, "It stops \"now\".");
    settle();
    assert_eq!(run.ui().get_stage(), "Sending the report");
    shot_both("update-sending", &run.c.window);
    assert!(
        pc.updates().join("report.json").exists(),
        "kept until it is sent"
    );
    run.work();
    let report = pc.reports.lock().unwrap()[0].clone();
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(
        (&report["kind"], &report["words"]),
        (&"Light".into(), &"It stops \"now\".".into())
    );
    assert_eq!(
        (&report["version"], &report["back_to"]),
        (&"1.4.0".into(), &"1.3.0".into())
    );
    assert!(!pc.updates().join("report.json").exists());
    assert!(run.c.host.links.borrow().is_empty(), "no browser");
    assert_eq!(pc.ran.lock().unwrap().len(), 1, "and then it goes back");
}

#[test]
fn a_report_that_could_not_go_out_is_sent_at_the_next_start() {
    let mut pc = Pc::new(&["1.4.0"]);
    pc.relay = Some(Sent::Later);
    let run = pc.start("1.4.0");
    run.work();
    run.report(2, "It crashes.");
    run.work();
    assert!(error(&run.c.window).starts_with("Couldn't send the report now."));
    assert_eq!(run.ui().get_phase(), UpdatePhase::Current);
    drop(run);
    pc.relay = Some(Sent::Posted);
    let run = pc.start("1.4.0");
    run.work();
    let sent = pc.reports.lock().unwrap().clone();
    assert_eq!((sent.len(), &sent[0]), (2, &sent[1]), "the same one");
    drop(run);
    pc.start("1.4.0").work();
    assert_eq!(pc.reports.lock().unwrap().len(), 2, "once");
}

#[test]
fn a_report_that_the_relay_refuses_opens_on_github() {
    let mut pc = Pc::new(&["1.4.0"]);
    pc.relay = Some(Sent::Refused);
    let run = pc.start("1.4.0");
    run.work();
    run.report(2, "It crashes.");
    run.work();
    assert!(run.c.host.links.borrow()[0].contains("It%20crashes."));
    assert!(!pc.updates().join("report.json").exists());
}
