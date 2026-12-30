//! The driver of a keyboard maker, from consent to removal: real install jobs with a fake network, a fake daemon and a
//! temp folder for the drivers.

use std::{cell::RefCell, rc::Rc, sync::atomic::Ordering};

use gui::{
    KeyboardUi, LightingUi, MainWindow, Screen, Sdk, SdkPhase,
    app::{App, Tag},
    client::Incoming,
    sdk::Msg,
};
use led_core::{
    DeviceId, Settings,
    device::{DeviceEntry, DeviceStatus, Event, SdkOffer},
    ipc::{Request, Response},
};
use slint::{ComponentHandle, Model as _, platform::Key};

use super::drivers::{CORSAIR, Drivers, RAZER, WOOTING, url_of, wooting_offer};
use crate::support::{
    Sent, StubHost, advance, go, open_window, press_key, press_text, recorder, set_dark, settle,
    shell, shot, shot_both,
};

struct Rig {
    window: MainWindow,
    app: Rc<App>,
    sent: Sent,
    drivers: Drivers,
    /// What the daemon is asked for the driver, in order.
    asked: RefCell<Vec<Request>>,
    /// The daemon's reply to `ReloadProvider`: `Ok` unless set.
    refuse_reload: RefCell<Option<String>>,
}

impl Rig {
    /// Wooting: nothing installed. Razer: installed and current. Corsair: 4.0.0 installed, 4.1.0 listed.
    fn new() -> Self {
        Self::with(&[(RAZER, "3.1.0"), (CORSAIR, "4.0.0")])
    }

    fn with(installed: &[(&str, &str)]) -> Self {
        let window = open_window();
        let (drivers, env) = Drivers::new(&[WOOTING, RAZER, CORSAIR], installed);
        let sent: Sent = Rc::default();
        let app = App::new(&window, recorder(&sent), Rc::new(StubHost::default()));
        app.enable_sdk(env);
        Self {
            window,
            app,
            sent,
            drivers,
            asked: RefCell::default(),
            refuse_reload: RefCell::default(),
        }
    }

    fn lighting(&self) -> LightingUi<'_> {
        self.window.global::<LightingUi>()
    }

    fn ui(&self) -> KeyboardUi<'_> {
        self.window.global::<KeyboardUi>()
    }

    /// Picks `text` in the menu of the other drivers.
    fn pick(&self, text: &str) {
        let rows = self.ui().get_other_drivers();
        let row = rows
            .iter()
            .position(|r| r.text == text)
            .unwrap_or_else(|| panic!("no {text}: {:?}", self.others()));
        self.ui().invoke_other_driver_picked(row as i32);
    }

    /// The menu of the other drivers: what each row does, and how that driver is.
    fn others(&self) -> Vec<(String, String)> {
        let rows = self.ui().get_other_drivers();
        rows.iter().map(|r| (r.text.into(), r.sub.into())).collect()
    }

    /// The driver of the keyboard: how it is.
    fn line(&self) -> String {
        self.ui().get_driver().line.into()
    }

    fn sdk(&self) -> Sdk<'_> {
        self.window.global::<Sdk>()
    }

    /// Runs the waiting jobs, delivers what they report, and answers the daemon, until nothing is left.
    fn pump(&self) {
        loop {
            settle();
            let mut moved = false;
            loop {
                let job = self.drivers.jobs.borrow_mut().pop_front();
                let Some(job) = job else { break };
                job();
                moved = true;
            }
            loop {
                let msg = self.drivers.inbox.lock().unwrap().pop_front();
                let Some(msg) = msg else { break };
                self.app.sdk_msg(msg);
                moved = true;
            }
            let batch = std::mem::take(&mut *self.sent.borrow_mut());
            for (request, tag) in batch {
                moved = true;
                if let Tag::Sdk(..) = tag {
                    let reply = match (&request, self.refuse_reload.borrow().clone()) {
                        (Request::ReloadProvider { .. }, Some(why)) => Response::Error(why),
                        _ => Response::Ok,
                    };
                    self.asked.borrow_mut().push(request);
                    self.app.handle(Incoming::Reply(tag, reply));
                }
            }
            if !moved {
                break;
            }
        }
    }

    fn device(&self, id: &str, status: DeviceStatus, offer: Option<SdkOffer>) {
        let entry = DeviceEntry {
            id: DeviceId(id.into()),
            provider: "wooting-rgb".into(),
            name: "Wooting 80HE".into(),
            usb: (0x31E3, 0x1400),
            status,
            layout: None,
            caps: None,
            sdk_offer: offer.map(Box::new),
            switch: None,
            legends: Default::default(),
            profile: None,
        };
        self.app
            .handle(Incoming::Event(Event::DeviceChanged(entry)));
    }
}

fn reload(id: &str) -> Request {
    Request::ReloadProvider { id: id.into() }
}

fn unload(id: &str) -> Request {
    Request::UnloadProvider { id: id.into() }
}

#[test]
fn the_sdk_flow_through_the_window() {
    let rig = Rig::new();
    let lighting = rig.lighting();
    let sdk = rig.sdk();
    rig.device("d1", DeviceStatus::SdkMissing, Some(wooting_offer()));

    // ---- The setup of a keyboard that needs its driver, and the drivers of other makers ----
    go(&rig.window, Screen::Keyboard);
    settle();
    let row = |text: &str, sub: &str| (text.to_owned(), sub.to_owned());
    assert_eq!(rig.line(), "Not installed");
    assert_eq!(
        rig.others(),
        [
            row("Remove Razer Chroma SDK", "3.1.0, up to date"),
            row("Update Corsair iCUE SDK", "4.1.0 is ready, you have 4.0.0"),
            row("Remove Corsair iCUE SDK", "4.1.0 is ready, you have 4.0.0"),
        ]
    );
    assert_eq!(rig.ui().get_state_action(), "Install driver");
    assert_eq!(rig.ui().get_driver_action(), "Install driver");
    assert_eq!(
        sdk.get_update_text(),
        "Corsair iCUE SDK 4.1.0 is ready. You have 4.0.0."
    );
    shot_both("kb-driver-notice", &rig.window);

    // ---- Lighting offers the same install ----
    go(&rig.window, Screen::Lighting);
    settle();
    assert_eq!(lighting.get_sub_action(), "Install driver");
    go(&rig.window, Screen::Keyboard);

    // ---- Consent: from the setup, then "Not now", then from Lighting ----
    rig.ui().invoke_driver_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    assert_eq!(sdk.get_title(), "Install the Wooting driver?");
    let facts: Vec<(String, String)> = sdk
        .get_facts()
        .iter()
        .map(|f| (f.label.to_string(), f.value.to_string()))
        .collect();
    assert!(
        facts
            .iter()
            .any(|f| f.0 == "Download" && f.1.ends_with("KB from dl.example.test")),
        "{facts:?}"
    );
    assert!(
        facts
            .iter()
            .any(|f| f.0 == "Goes to" && f.1.contains("wooting-rgb")),
        "{facts:?}"
    );
    for wanted in ["Driver", "Licence", "Source code"] {
        assert!(facts.iter().any(|f| f.0 == wanted), "{wanted}: {facts:?}");
    }
    shot("kb-install-dark");
    crate::support::resize(900, 600);
    shot("kb-install-dark-900x600");
    crate::support::resize(crate::support::WIDTH, crate::support::HEIGHT);
    sdk.invoke_cancel_clicked();
    settle();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert!(
        rig.drivers.jobs.borrow().is_empty() && rig.asked.borrow().is_empty(),
        "Cancel starts nothing"
    );
    go(&rig.window, Screen::Lighting);
    lighting.invoke_sub_action_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    go(&rig.window, Screen::Keyboard);

    // ---- Download: the bar fills while the worker runs ----
    sdk.invoke_primary_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Working);
    assert_eq!(
        rig.drivers.jobs.borrow().len(),
        1,
        "one worker, started at once"
    );
    let total: u64 = 180_000 + 22 + 100;
    rig.app.sdk_msg(Msg::Progress {
        job: 1,
        done: (total * 45).div_ceil(100),
        total,
    });
    assert!(
        (sdk.get_progress() - 0.45).abs() < 0.01,
        "{}",
        sdk.get_progress()
    );
    assert!(
        sdk.get_stage().starts_with("Downloading, "),
        "{}",
        sdk.get_stage()
    );
    assert_eq!(rig.line(), "Installing, 45%");
    assert!(
        rig.others().is_empty() && rig.ui().get_driver_action().is_empty(),
        "one driver at a time"
    );
    shot("kb-progress-dark");

    // ---- The network is down: plain words and "Try again" ----
    let url = url_of("wooting-rgb", "1.8.0");
    let zip = rig.drivers.net.routes.lock().unwrap().remove(&url).unwrap();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::Failed);
    assert_eq!(
        sdk.get_error(),
        "Couldn't reach dl.example.test. Check your internet connection and try again."
    );
    assert_eq!(rig.line(), "The last try failed");
    assert!(
        rig.asked.borrow().is_empty(),
        "the daemon is not asked about a download that failed"
    );
    shot("kb-install-error-dark");

    // ---- Again with the network back: installed, loaded, confirmed ----
    rig.drivers.net.routes.lock().unwrap().insert(url, zip);
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(*rig.asked.borrow(), [reload("wooting-rgb")]);
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "Wooting RGB SDK 1.8.0 installed"
    );
    assert_eq!(rig.line(), "1.8.0, up to date");
    assert_eq!(rig.drivers.versions("wooting-rgb"), ["1.8.0"]);
    rig.asked.borrow_mut().clear();

    // ---- Update: installed beside the old one, loaded, and only then the old one is deleted ----
    rig.pick("Update Corsair iCUE SDK");
    assert_eq!(sdk.get_title(), "Update the Corsair driver?");
    shot("kb-update-ask-dark");
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(*rig.asked.borrow(), [reload("corsair-icue")]);
    assert_eq!(rig.drivers.versions("corsair-icue"), ["4.1.0"]);
    assert!(
        rig.others()
            .contains(&row("Remove Corsair iCUE SDK", "4.1.0, up to date"))
    );
    assert_eq!(sdk.get_update_text(), "", "nothing left to update");
    rig.asked.borrow_mut().clear();

    // ---- A load that fails puts things back: Razer is removed, then installed with a daemon that refuses ----
    rig.pick("Remove Razer Chroma SDK");
    assert_eq!(sdk.get_phase(), SdkPhase::ConfirmRemove);
    assert_eq!(sdk.get_title(), "Remove the Razer driver?");
    shot("kb-remove-dark");
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(
        *rig.asked.borrow(),
        [unload("razer-chroma"), reload("razer-chroma")]
    );
    assert!(
        rig.others()
            .contains(&row("Install Razer Chroma SDK", "Not installed"))
    );
    assert!(rig.drivers.versions("razer-chroma").is_empty());
    rig.asked.borrow_mut().clear();

    *rig.refuse_reload.borrow_mut() = Some("Windows blocked the library".into());
    rig.pick("Install Razer Chroma SDK");
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::Failed);
    assert!(
        sdk.get_error().contains("Windows blocked the library"),
        "{}",
        sdk.get_error()
    );
    assert!(
        rig.drivers.versions("razer-chroma").is_empty(),
        "a failed first install leaves nothing behind"
    );
    sdk.invoke_cancel_clicked();
    assert!(
        rig.others()
            .contains(&row("Install Razer Chroma SDK", "The last try failed"))
    );
    *rig.refuse_reload.borrow_mut() = None;
    rig.asked.borrow_mut().clear();

    // ---- Cancel during the download: no daemon request, no files ----
    rig.pick("Install Razer Chroma SDK");
    sdk.invoke_primary_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Working);
    sdk.invoke_cancel_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    rig.pump();
    assert!(rig.asked.borrow().is_empty());
    assert!(rig.drivers.versions("razer-chroma").is_empty());

    // ---- `--install <id>` of what is installed and current: a snack, no dialog ----
    rig.app.open_install("wooting-rgb");
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "Wooting RGB SDK is up to date"
    );

    // ---- The tray's "install driver" prompt reaches an open window as an event ----
    rig.app.handle(Incoming::Event(Event::OpenInstall {
        provider: "razer-chroma".into(),
    }));
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    assert_eq!(sdk.get_title(), "Install the Razer driver?");
    sdk.invoke_cancel_clicked();

    // ---- The daily check: once per 24 h, only while the setting is on ----
    rig.drivers.refreshes.store(0, Ordering::Relaxed);
    let settings = |on: bool| Settings {
        check_sdk_updates: on,
        ..Settings::default()
    };
    let load = |on: bool| {
        rig.app.handle(Incoming::Reply(
            Tag::GetSettings,
            Response::Settings(settings(on)),
        ));
        rig.pump();
        rig.drivers.refreshes.load(Ordering::Relaxed)
    };
    assert_eq!(load(false), 0, "the setting is off");
    assert_eq!(load(true), 1, "first check");
    assert_eq!(load(true), 1, "the same day: no second request");
    rig.drivers.now.set(rig.drivers.now.get() + 86_400 - 1);
    assert_eq!(load(true), 1, "one second short of a day");
    rig.drivers.now.set(rig.drivers.now.get() + 1);
    assert_eq!(load(true), 2, "a day later");
    // The open window asks again on its own: the hourly tick runs the same throttle.
    rig.drivers.now.set(rig.drivers.now.get() + 86_400);
    advance(3_600_000);
    slint::platform::update_timers_and_animations();
    rig.pump();
    assert_eq!(
        rig.drivers.refreshes.load(Ordering::Relaxed),
        3,
        "the hourly tick found it due"
    );
}

/// The notice of an update: "Update" asks first, "Later" puts it away.
#[test]
fn the_notice_of_an_update() {
    let rig = Rig::new();
    let sdk = rig.sdk();
    settle();
    assert!(!sdk.get_update_text().is_empty());
    sdk.invoke_update_all();
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    assert!(
        rig.drivers.jobs.borrow().is_empty(),
        "nothing is downloaded before Update is pressed"
    );
    assert_eq!(sdk.get_update_text(), "", "the dialog says it now");
    sdk.invoke_cancel_clicked();
    assert!(!sdk.get_update_text().is_empty());
    sdk.invoke_later();
    assert_eq!(sdk.get_update_text(), "");
}

/// "Updates are ready for 2 drivers": one consent after the other, until none is left.
#[test]
fn the_notice_of_two_updates_asks_for_both() {
    let rig = Rig::with(&[(RAZER, "3.0.0"), (CORSAIR, "4.0.0")]);
    let sdk = rig.sdk();
    settle();
    assert_eq!(sdk.get_update_text(), "Updates are ready for 2 drivers.");
    sdk.invoke_update_all();
    let first = sdk.get_title();
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::Consent, "the second one");
    assert_ne!(sdk.get_title(), first);
    // A request for another driver meanwhile says why nothing happens.
    sdk.invoke_primary_clicked();
    rig.app.open_install(WOOTING);
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "Another driver is busy. Try again when it is done."
    );
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(sdk.get_update_text(), "");
}

/// The dialog with the keys alone: Enter does what the main button says, Esc is always the safe way.
#[test]
fn the_dialog_without_a_mouse() {
    let rig = Rig::new();
    let (sdk, w) = (rig.sdk(), &rig.window);
    rig.device("d1", DeviceStatus::SdkMissing, Some(wooting_offer()));
    go(w, Screen::Keyboard);
    set_dark(w, false);
    settle();
    rig.ui().invoke_driver_clicked();
    shot("kb-install-light");
    press_key(w, Key::Escape);
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert!(rig.drivers.jobs.borrow().is_empty());
    rig.ui().invoke_driver_clicked();
    settle();
    assert!(
        rig.drivers.jobs.borrow().is_empty(),
        "it waits for the user"
    );
    // The licence, the source, "Not now", "Install".
    for _ in 0..4 {
        press_key(w, Key::Tab);
    }
    press_text(w, "\n");
    assert_eq!(sdk.get_phase(), SdkPhase::Working);
    // Esc stops the download.
    press_key(w, Key::Escape);
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    rig.pump();
    assert!(rig.drivers.versions(WOOTING).is_empty());
}
