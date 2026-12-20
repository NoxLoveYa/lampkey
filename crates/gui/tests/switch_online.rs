//! The online switch list through the window (`docs/SWITCHES.md` §4.2), against a fixture transport: nothing is asked
//! at start, the first picker open asks once, a newer list replaces the built-in one and is cached, and the next picker
//! open (and the next run, from the cache) does not ask again. The failure answers are tested in `online.rs`.
//!
//! One `#[test]` only: a process can set the Slint platform once.

mod switch_rig;

use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use catalog::{FetchError, Response, Transport};
use gui::{Screen, SwitchBadge};
use led_core::{
    device::DeviceStatus,
    switch_index::Index,
    switches::{NEUTRAL, Status, SwitchSetting},
};
use slint::Model as _;
use switch_rig::{LIST_URL, Rig, SELECT_AT, builtin_index, click, device, key, press_text, settle};

struct Served {
    asked: AtomicUsize,
    json: String,
}

impl Transport for Served {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        assert_eq!(url, LIST_URL);
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(Response {
            content_length: Some(self.json.len() as u64),
            body: Box::new(Cursor::new(self.json.clone().into_bytes())),
        })
    }
}

/// The built-in list one day later, with the first Gateron switch measured.
fn newer() -> Index {
    let old = builtin_index();
    let mut switches = old.switches.clone();
    let jade = switches
        .iter_mut()
        .find(|e| e.id == "gateron/magnetic-jade")
        .unwrap();
    jade.gains = Some([1.0, 0.96, 0.92]);
    jade.status = Status::Unverified;
    jade.n = 1;
    Index::new("2026-12-21T09:00:00Z".into(), "b".repeat(40), switches)
}

#[test]
fn the_online_list_is_asked_once_on_the_first_picker_open() {
    let served = Arc::new(Served {
        asked: AtomicUsize::new(0),
        json: newer().to_json().unwrap(),
    });
    let rig = Rig::new(Some(served.clone()));
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(SwitchSetting::new(
            "gateron/magnetic-jade",
            "Magnetic Jade",
            NEUTRAL,
        )),
    ));
    rig.set_device(device(
        "d2",
        "Wooting Two HE",
        DeviceStatus::Disconnected,
        None,
    ));
    rig.model().set_screen(Screen::Devices);
    settle();
    assert_eq!(served.asked.load(Ordering::SeqCst), 0, "nothing at start");

    click(&rig.window, SELECT_AT);
    assert!(rig.sw().get_picker_open());
    assert_eq!(
        served.asked.load(Ordering::SeqCst),
        1,
        "the first open asks"
    );
    assert_eq!(
        rig.sw().get_footer(),
        "Built-in list of 2026-12-20",
        "the answer is still on its way back to the UI thread"
    );
    assert_eq!(
        rig.row_of("gateron/magnetic-jade").badge,
        SwitchBadge::Unmeasured
    );

    // The user moves the highlight while the list is on its way: the list arriving does not take the place away.
    let highlighted = |rig: &Rig| {
        let at = rig.sw().get_highlight();
        let row = rig.sw().get_rows().row_data(at as usize);
        row.expect("a row is highlighted").id.to_string()
    };
    assert_eq!(highlighted(&rig), "gateron/magnetic-jade");
    press_text(&rig.window, &key(slint::platform::Key::DownArrow));
    let moved = highlighted(&rig);
    assert_ne!(moved, "gateron/magnetic-jade", "the arrow key moved it");

    assert_eq!(rig.deliver(), 1);
    assert_eq!(
        highlighted(&rig),
        moved,
        "the highlight stays where the user put it"
    );
    assert_eq!(rig.sw().get_footer(), "Online list of 2026-12-21");
    assert_eq!(
        rig.row_of("gateron/magnetic-jade").badge,
        SwitchBadge::Unverified
    );
    assert!(rig.cache.exists(), "a newer list is kept for the next run");

    // Closing and opening again does not ask again.
    press_text(&rig.window, &key(slint::platform::Key::Escape));
    assert!(!rig.sw().get_picker_open());
    click(&rig.window, SELECT_AT);
    assert!(rig.sw().get_picker_open());
    assert_eq!(served.asked.load(Ordering::SeqCst), 1);
    assert_eq!(rig.deliver(), 0);
}
