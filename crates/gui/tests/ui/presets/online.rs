//! The online presets: a fake GitHub, with jobs that run when the test lets them.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use effects::{Compositor, KeyGrid};
use gui::{
    MatchUi, PickerUi, PresetUi, PresetsShow, PresetsUi, Screen,
    app::LookState,
    online::{Backend, Env, Msg},
};
use led_core::{
    KeyEvent, KeyId, KeyState,
    ipc::Request,
    preset::{Preset, PresetId},
    preset_index::{Index, frame_hex},
};
use slint::{ComponentHandle, Model as _, platform::Key};

use super::{
    changes_the_keyboard,
    samples::{board, card, card_line, go_to, on_board, open},
};
use crate::support::{
    catalog::{
        self as fixture, DAWN, FakeNet, INDEX_URL, NUMPAD_GLOW, Published, SUNRISE, TIDE, TWILIGHT,
        file_url,
    },
    daemon::{Ctx, paint_keys},
    go, nav, press_key, render, settle, shot, shot_both,
};

type Jobs = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

const ONLINE: i32 = 2;
const HOUR: u64 = 3_600;

pub struct Online {
    pub c: Ctx,
    net: Arc<FakeNet>,
    published: Published,
    jobs: Jobs,
    inbox: Arc<Mutex<VecDeque<Msg>>>,
    clock: Rc<Cell<u64>>,
}

impl Online {
    /// The page of the online presets in a run of the app that has asked for nothing yet.
    fn start() -> Self {
        let c = on_board("60he-plus-ansi", &[]);
        let net = Arc::new(FakeNet::default());
        let mut published = fixture::publish(&[SUNRISE, NUMPAD_GLOW, TIDE, TWILIGHT, DAWN]);
        for entry in &mut published.index.presets {
            entry.frame = picture(&published.files[&entry.id.to_string()]);
        }
        net.put(&published);
        let on = Self {
            c,
            net,
            published,
            jobs: Rc::default(),
            inbox: Arc::default(),
            clock: Rc::new(Cell::new(1_800_000_000)),
        };
        on.enable();
        go_to(&on.c, Screen::Presets);
        on.ui().invoke_source_picked(ONLINE);
        on
    }

    /// Gives the app its network, as at every start of it: what is in the cache folder stays.
    fn enable(&self) {
        let (queue, deferred) = (self.inbox.clone(), self.jobs.clone());
        let clock = self.clock.clone();
        self.c.app.enable_online(Env::new(
            Backend::new(
                self.net.clone(),
                self.dir(),
                INDEX_URL.into(),
                fixture::FILES_URL.into(),
            ),
            Arc::new(move |msg| queue.lock().unwrap().push_back(msg)),
            Box::new(move |job| deferred.borrow_mut().push_back(job)),
            Box::new(move || clock.get()),
        ));
    }

    /// The page with its list, asked for by the button.
    fn listed() -> Self {
        let on = Self::start();
        on.ui().invoke_empty_clicked();
        on.run();
        on
    }

    fn dir(&self) -> std::path::PathBuf {
        self.c.files().join("online-presets")
    }

    fn ui(&self) -> PresetsUi<'_> {
        self.c.window.global::<PresetsUi>()
    }

    fn detail(&self) -> PresetUi<'_> {
        self.c.window.global::<PresetUi>()
    }

    /// Runs the waiting jobs, delivers what they report, and answers the daemon, until nothing is left. Returns what
    /// the app asked the daemon.
    fn run(&self) -> Vec<Request> {
        let mut asked = Vec::new();
        loop {
            let mut moved = false;
            while let Some(job) = self.next_job() {
                job();
                moved = true;
            }
            loop {
                let msg = self.inbox.lock().unwrap().pop_front();
                let Some(msg) = msg else { break };
                self.c.app.online_msg(msg);
                moved = true;
            }
            asked.extend(self.c.pump());
            if !moved && self.jobs.borrow().is_empty() {
                return asked;
            }
        }
    }

    fn next_job(&self) -> Option<Box<dyn FnOnce() + Send>> {
        self.jobs.borrow_mut().pop_front()
    }

    fn state(&self, name: &str) -> String {
        let start = format!("{name}: ");
        let states = self.c.app.online_states().into_iter();
        let mut state = states.filter_map(|s| Some(s.strip_prefix(&start)?.to_owned()));
        state.next().unwrap_or_else(|| panic!("no online {name}"))
    }

    fn use_card(&self, name: &str) {
        self.ui().invoke_use(card(&self.c, name));
    }

    fn button_works(&self, name: &str) -> bool {
        let at = card(&self.c, name) as usize;
        self.ui().get_cards().row_data(at).unwrap().action_enabled
    }

    fn later(&self, secs: u64) {
        self.clock.set(self.clock.get() + secs);
    }
}

/// The picture the repository makes of a preset for its list.
pub fn picture(json: &[u8]) -> String {
    let preset = Preset::parse(std::str::from_utf8(json).unwrap(), 64 * 1024).unwrap();
    let on = preset
        .layout
        .as_ref()
        .map(|l| l.id.trim_start_matches("wooting/"));
    let layout = board(on.unwrap_or("two-he-iso"));
    let grid = KeyGrid::from_layout(&layout);
    let mut lights = Compositor::new(&preset.layers);
    let ms = Duration::from_millis;
    let press = KeyEvent {
        key: KeyId::KeyH,
        state: KeyState::Down,
        t: ms(500),
    };
    let mut frame = Vec::new();
    for t in (0..=1100).step_by(100) {
        let pressed: &[KeyEvent] = if t == 500 { &[press] } else { &[] };
        let step = ms(if t == 0 { 0 } else { 100 });
        frame = lights.render(&grid.ctx(ms(t), step, pressed)).0.into_vec();
    }
    frame_hex(&frame)
}

fn id(s: &str) -> PresetId {
    s.parse().unwrap()
}

#[test]
fn nothing_is_asked_before_the_button_and_the_list_once() {
    let on = Online::start();
    let ui = on.ui();
    settle();
    on.run();
    assert_eq!(on.net.total(), 0, "looking at the page asks for nothing");
    assert_eq!(ui.get_show(), PresetsShow::Empty);
    assert_eq!(ui.get_empty_title(), "Presets other people made");
    assert_eq!(ui.get_empty_main(), "Show online presets");
    assert!(!ui.get_filterable());
    shot_both("presets-online-ask", &on.c.window);
    ui.invoke_refresh();
    on.run();
    assert_eq!(on.net.total(), 0, "nor does F5");

    // The button asks. Until the list is here, Stop goes back to the question.
    ui.invoke_empty_clicked();
    assert_eq!(on.net.total(), 0, "the request is the worker's");
    assert_eq!(ui.get_show(), PresetsShow::Waiting);
    assert_eq!(ui.get_band(), "Getting the online list");
    assert_eq!(ui.get_band_action(), "Stop");
    settle();
    shot_both("presets-online-waiting", &on.c.window);
    ui.invoke_band_clicked();
    on.run();
    assert_eq!(ui.get_empty_main(), "Show online presets");
    assert!(
        ui.get_cards().row_count() == 0,
        "the late answer is ignored"
    );

    let before = on.net.count(INDEX_URL);
    ui.invoke_empty_clicked();
    on.run();
    assert_eq!(on.net.count(INDEX_URL), before + 1);
    let names = ["Sunrise", "Dawn", "Numpad glow", "Tide", "Twilight"];
    assert_eq!(on.c.app.preset_card_names().len(), names.len());
    for name in names {
        assert_eq!(on.state(name), "Idle", "no file was fetched");
    }
    assert_eq!(
        (ui.get_count().as_str(), ui.get_band().as_str()),
        ("5 presets", "")
    );
    assert_eq!(card_line(&on.c, "Sunrise"), "Warm light over a calm base.");
    assert_eq!(
        card_line(&on.c, "Numpad glow"),
        "2 keys don't fit your 60HE+"
    );
    settle();
    shot_both("presets-online", &on.c.window);

    // While it is fresh it is not fetched again; an hour later it is, once.
    let asked = on.net.count(INDEX_URL);
    let again = || {
        go_to(&on.c, Screen::Lighting);
        go_to(&on.c, Screen::Presets);
        on.run();
        on.net.count(INDEX_URL) - asked
    };
    assert_eq!(again(), 0);
    on.later(HOUR + 1);
    assert_eq!(again(), 1);
    assert_eq!(again(), 1);
}

#[test]
fn a_preset_that_stays_open_is_downloaded_and_one_passed_over_is_not() {
    let on = Online::listed();
    let ui = on.detail();
    on.ui().invoke_open(card(&on.c, "Tide"));
    ui.invoke_step(1);
    let name = ui.get_title().to_string();
    let file = file_url(&format!("effect/{}", name.to_lowercase()));
    assert_eq!(on.state(&name), "Idle");
    settle();
    assert_eq!(on.state("Tide"), "Idle");
    assert_eq!(on.state(&name), "Downloading(0)");
    assert_eq!(ui.get_sub(), "Getting it, 0%");
    on.c.app.online_msg(Msg::Progress {
        round: 0,
        id: id(&format!("effect/{}", name.to_lowercase())),
        pct: 40,
    });
    assert_eq!(ui.get_sub(), "Getting it, 40%");
    shot_both("preset-online-getting", &on.c.window);
    on.run();
    assert_eq!(on.state(&name), "Ready");
    assert_eq!(
        (on.net.count(&file), on.net.count(&file_url("effect/tide"))),
        (1, 0)
    );
    assert!(ui.get_main_enabled());
    assert_eq!(ui.get_by(), "kiko");

    // The Presets tab of the picker lists what was downloaded, not what the list only names.
    go(&on.c.window, Screen::Picker);
    settle();
    let picker = on.c.window.global::<PickerUi>();
    picker.invoke_pick_tab(1);
    let mut offered: Vec<String> = Vec::new();
    for role in 0..4 {
        picker.invoke_pick_chip(role);
        settle();
        offered.extend(picker.get_cards().iter().map(|c| c.name.to_string()));
    }
    assert!(offered.contains(&name) && !offered.contains(&"Tide".to_owned()));

    // It is downloaded once, also when the app starts again.
    on.enable();
    open(&on.c, &format!("online/effect/{}", name.to_lowercase()));
    settle();
    on.run();
    assert_eq!(on.net.count(&file), 1);
}

#[test]
fn use_downloads_first_and_choose_keys_waits_for_the_file() {
    let on = Online::listed();
    on.use_card("Sunrise");
    assert_eq!(on.state("Sunrise"), "Downloading(0)");
    assert_eq!(card_line(&on.c, "Sunrise"), "Getting it, 0%");
    assert!(!on.button_works("Sunrise"));
    on.c.app.online_msg(Msg::Progress {
        round: 0,
        id: id("profile/sunrise"),
        pct: 40,
    });
    assert_eq!(card_line(&on.c, "Sunrise"), "Getting it, 40%");
    on.run();
    let used = |id: &str| LookState::Preset {
        key: format!("online/{id}"),
    };
    assert_eq!(on.c.app.look_head().state, used("profile/sunrise"));
    assert_eq!(on.c.draft().layers.len(), 2);

    // Painted keys that don't fit: its page leads to them, and leaving there changes nothing.
    let before = on.c.draft();
    open(&on.c, "online/effect/numpad-glow");
    settle();
    assert_eq!(on.state("Numpad glow"), "Downloading(0)");
    // Its button can be pressed while the file is on its way, once.
    let page = on.detail();
    assert_eq!(
        (page.get_main().as_str(), page.get_main_enabled()),
        ("Use", true)
    );
    assert!(page.get_misfit() && page.get_can_place());
    page.invoke_place();
    assert!(!page.get_main_enabled() && page.get_misfit() && !page.get_can_place());
    on.run();
    assert_eq!(nav(&on.c.window).get_screen(), Screen::Match);
    let keys = on.c.window.global::<MatchUi>();
    assert_eq!(keys.get_title(), "Choose keys for Numpad glow");
    assert_eq!(keys.get_heading(), "2 keys without a place");
    // One Esc lets go of the chosen key, the next leaves.
    settle();
    press_key(&on.c.window, Key::Escape);
    press_key(&on.c.window, Key::Escape);
    assert!(!changes_the_keyboard(&on.c.pump()));
    assert_eq!(nav(&on.c.window).get_screen(), Screen::Preset);
    assert_eq!(on.c.draft(), before);

    on.detail().invoke_place();
    on.c.pump();
    keys.invoke_leave_rest();
    keys.invoke_use();
    on.c.pump();
    assert_eq!(on.c.app.look_head().state, used("effect/numpad-glow"));
    assert_eq!(paint_keys(&on.c.draft(), 0), 1, "the two left out are gone");
}

#[test]
fn without_a_connection_the_kept_list_stays_and_what_is_not_here_waits() {
    let on = Online::listed();
    let (ui, page) = (on.ui(), on.detail());
    on.use_card("Tide");
    on.run();
    go_to(&on.c, Screen::Presets);
    on.later(2 * 24 * HOUR + 5);
    on.net.set_offline(true);
    ui.invoke_refresh();
    on.run();
    let band = "Can't reach GitHub. These are the presets from your last visit, 2 days ago.";
    assert_eq!(ui.get_band(), band);
    assert_eq!(ui.get_band_action(), "Try again");
    assert_eq!(on.c.app.preset_card_names().len(), 5);
    assert!(!on.button_works("Twilight"));
    settle();
    shot_both("presets-online-offline", &on.c.window);

    let asked = on.net.total();
    on.use_card("Twilight");
    open(&on.c, "online/effect/twilight");
    settle();
    on.run();
    assert_eq!(on.net.total(), asked, "it is known: nothing is asked");
    assert_eq!(
        page.get_sub(),
        "Not on this computer yet. It needs a connection."
    );
    assert!(!page.get_main_enabled() && !page.get_save_enabled());
    shot_both("preset-online-offline", &on.c.window);
    open(&on.c, "online/effect/tide");
    assert!(page.get_main_enabled(), "a downloaded one still works");

    // The connection is back: Try again on its page gets the file.
    on.net.set_offline(false);
    open(&on.c, "online/effect/twilight");
    assert_eq!(page.get_sub_action(), "Try again");
    page.invoke_sub_clicked();
    on.run();
    assert_eq!(on.state("Twilight"), "Ready");
    go_to(&on.c, Screen::Presets);
    ui.invoke_band_clicked();
    on.run();
    assert_eq!(ui.get_band(), "");
}

#[test]
fn a_kept_list_is_not_shown_before_the_button_and_then_at_once() {
    let on = Online::listed();
    // Another run of the app, with no network at all.
    let next = Online {
        c: on_board("60he-plus-ansi", &[]),
        net: Arc::new(FakeNet::default()),
        published: fixture::publish(&[]),
        jobs: Rc::default(),
        inbox: Arc::default(),
        clock: on.clock.clone(),
    };
    copy_dir(&on.dir(), &next.dir());
    next.later(3 * HOUR);
    next.net.set_offline(true);
    next.enable();
    go_to(&next.c, Screen::Presets);
    next.ui().invoke_source_picked(ONLINE);
    next.run();
    assert_eq!(next.net.total(), 0);
    assert_eq!(next.ui().get_empty_main(), "Show online presets");
    next.ui().invoke_empty_clicked();
    assert_eq!(
        next.c.app.preset_card_names().len(),
        5,
        "the kept list, at once"
    );
    assert_eq!(next.ui().get_band(), "Getting the online list");
    next.run();
    let band = next.ui().get_band();
    assert!(band.ends_with("from your last visit, 3 h ago."), "{band}");
    // Stop with a list keeps it.
    next.ui().invoke_band_clicked();
    assert_eq!(next.ui().get_band_action(), "Stop");
    next.ui().invoke_band_clicked();
    next.run();
    assert_eq!(next.c.app.preset_card_names().len(), 5);
}

/// The files in the cache are read on a worker: the entry is listed at once and gets its preset when that is done.
#[test]
fn the_downloaded_presets_are_read_behind_the_list() {
    let on = Online::listed();
    on.use_card("Sunrise");
    on.run();
    assert_eq!(on.state("Sunrise"), "Ready");
    // Another run of the app, with the same cache.
    let next = Online {
        c: on_board("60he-plus-ansi", &[]),
        net: on.net.clone(),
        published: fixture::publish(&[]),
        jobs: Rc::default(),
        inbox: Arc::default(),
        clock: on.clock.clone(),
    };
    copy_dir(&on.dir(), &next.dir());
    next.enable();
    assert_eq!(next.state("Sunrise"), "Cached");
    next.run();
    assert_eq!(next.state("Sunrise"), "Ready");
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for file in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(file.file_name());
        if file.file_type().unwrap().is_dir() {
            copy_dir(&file.path(), &to);
        } else {
            std::fs::copy(file.path(), to).unwrap();
        }
    }
}

#[test]
fn what_arrives_after_the_presets_were_left_is_ignored() {
    let on = Online::listed();
    on.later(HOUR + 1);
    on.net.set_offline(true);
    on.ui().invoke_refresh();
    go_to(&on.c, Screen::Lighting);
    on.run();
    on.net.set_offline(false);
    go_to(&on.c, Screen::Presets);
    on.run();
    assert_eq!(
        on.ui().get_band(),
        "",
        "the failure came too late to matter"
    );

    open(&on.c, "online/effect/twilight");
    settle();
    assert_eq!(on.state("Twilight"), "Downloading(0)");
    go_to(&on.c, Screen::Lighting);
    on.run();
    assert_eq!(on.state("Twilight"), "Idle");
}

#[test]
fn a_damaged_file_says_so_and_can_be_had_again() {
    let on = Online::listed();
    let page = on.detail();
    let good = on.published.files["effect/twilight"].clone();
    let bad = String::from_utf8(good.clone()).unwrap();
    let bad = bad.replacen("Twilight", "Twilighc", 1);
    on.net.serve(&file_url("effect/twilight"), bad.into_bytes());
    open(&on.c, "online/effect/twilight");
    settle();
    on.run();
    let damaged = "This preset is damaged. Try again later.";
    assert_eq!(page.get_sub(), damaged);
    assert_eq!(page.get_sub_action(), "Try again");
    shot_both("preset-online-damaged", &on.c.window);
    go_to(&on.c, Screen::Presets);
    assert_eq!(card_line(&on.c, "Twilight"), damaged);

    // Use tries again, and puts it on the keyboard when the file is good.
    on.net.serve(&file_url("effect/twilight"), good);
    on.use_card("Twilight");
    on.run();
    let key = "online/effect/twilight".to_owned();
    assert_eq!(on.c.app.look_head().state, LookState::Preset { key });
}

#[test]
fn a_preset_for_a_newer_app_says_which_and_cannot_be_used() {
    let on = Online::start();
    let mut published = fixture::publish(&[TIDE, DAWN]);
    let newer = published
        .index
        .presets
        .iter_mut()
        .find(|e| e.name == "Dawn");
    let newer = newer.unwrap();
    newer.schema = 99;
    newer.frame = picture(DAWN.1.as_bytes());
    newer.app = Some("9.4.0".into());
    on.net.put(&published);
    on.ui().invoke_empty_clicked();
    on.run();
    let needs = "Needs Lampkey 9.4.0 or newer";
    assert_eq!(card_line(&on.c, "Dawn"), needs);
    assert!(!on.button_works("Dawn") && on.button_works("Tide"));
    on.use_card("Dawn");
    assert!(!changes_the_keyboard(&on.run()));
    open(&on.c, "online/effect/dawn");
    let page = on.detail();
    assert!(!page.get_main_enabled() && !page.get_save_enabled());
    assert_eq!(
        (page.get_main_tip().as_str(), page.get_fit().as_str()),
        (needs, "Needs a newer Lampkey")
    );
    settle();
    shot_both("preset-online-newer", &on.c.window);
}

#[test]
fn no_list_at_all_says_why() {
    // The server has none: a quiet sentence, and what was kept is forgotten.
    let on = Online::listed();
    let ui = on.ui();
    on.net.missing(INDEX_URL);
    ui.invoke_refresh();
    on.run();
    assert_eq!(ui.get_empty_title(), "No online presets yet");
    assert!(ui.get_band().is_empty() && ui.get_empty_main().is_empty());
    go_to(&on.c, Screen::Lighting);
    go_to(&on.c, Screen::Presets);
    on.run();
    assert_eq!(ui.get_empty_title(), "No online presets yet");

    // No network, then a list this app cannot read, then a good one.
    on.net.set_offline(true);
    ui.invoke_refresh();
    on.run();
    assert_eq!(ui.get_empty_title(), "Can't reach GitHub");
    assert_eq!(ui.get_empty_main(), "Try again");
    settle();
    shot_both("presets-online-no-connection", &on.c.window);
    on.net.set_offline(false);
    on.net.serve(INDEX_URL, b"<html>".to_vec());
    ui.invoke_empty_clicked();
    on.run();
    assert_eq!(ui.get_empty_title(), "The online list can't be read");
    on.net.put(&on.published);
    ui.invoke_empty_clicked();
    on.run();
    assert_eq!(on.c.app.preset_card_names().len(), 5);
}

/// A file that comes back after a refresh listed another one under its id is dropped.
#[test]
fn a_late_file_of_an_older_list_is_not_kept() {
    let on = Online::listed();
    let stored = |sha: &str| on.dir().join("files").join(format!("{sha}.json")).exists();
    let other = TWILIGHT.1.replacen("#ff7a45", "#ff7a46", 1);
    let changed = [SUNRISE, NUMPAD_GLOW, TIDE, (TWILIGHT.0, &other), DAWN];
    let changed = fixture::publish(&changed);
    let sha_of = |p: &Published| {
        let entry = p.index.presets.iter().find(|e| e.id == id(TWILIGHT.0));
        entry.unwrap().sha256.clone()
    };
    let (old_sha, new_sha) = (sha_of(&on.published), sha_of(&changed));
    assert_ne!(old_sha, new_sha);
    open(&on.c, "online/effect/twilight");
    settle();
    assert_eq!(on.state("Twilight"), "Downloading(0)");
    // The download runs and answers, but the answer is not delivered yet.
    on.next_job().expect("the download is queued")();
    let late = on.inbox.lock().unwrap().pop_back();
    let late = late.expect("the download answered");
    assert!(matches!(late, Msg::Downloaded { .. }), "{late:?}");
    // The list is refreshed meanwhile and lists another file under the id.
    on.net.put(&changed);
    on.ui().invoke_refresh();
    on.run();
    // Now the old answer arrives.
    on.c.app.online_msg(late);
    assert_eq!(on.state("Twilight"), "Idle");
    assert!(!stored(&new_sha), "nothing is kept under the new hash");
    assert!(!stored(&old_sha), "the old file went with the old list");
    // It is open, so it is asked for again, and gets the new file.
    settle();
    on.run();
    assert_eq!(on.state("Twilight"), "Ready");
    assert!(stored(&new_sha) && !stored(&old_sha));
}

/// The list the repository publishes can be read, and what of it is built in is not shown twice.
#[test]
fn a_list_of_built_in_presets_has_nothing_new() {
    let on = Online::start();
    let list = concat!(env!("CARGO_MANIFEST_DIR"), "/../../presets/index.json");
    let json = std::fs::read_to_string(list).unwrap();
    let mut index = Index::parse(&json).unwrap();
    index
        .presets
        .retain(|e| e.id == id("effect/candy") || e.id == id("profile/aurora"));
    on.net
        .serve(INDEX_URL, index.to_json().unwrap().into_bytes());
    on.ui().invoke_empty_clicked();
    on.run();
    assert_eq!(on.ui().get_band(), "");
    assert_eq!(on.ui().get_empty_title(), "Nothing new online");
    assert!(on.ui().get_empty_main().is_empty());
}

#[test]
fn a_very_long_list_makes_only_the_cards_near_the_view() {
    let on = Online::start();
    let long: Vec<(String, String)> = (0..2000)
        .map(|i| {
            let json = format!(
                r##"{{ "schema": 2, "kind": "effect", "name": "Long {i:04}",
  "meta": {{ "author": "kiko", "tags": ["calm"], "app": "0.1.0" }}, "brightness": 1.0,
  "layers": [ {{ "effect": {{ "type": "static", "colors": ["#ffd9a0"] }} }} ] }}"##
            );
            (format!("effect/long-{i:04}"), json)
        })
        .collect();
    let long: Vec<(&str, &str)> = long.iter().map(|(i, j)| (i.as_str(), j.as_str())).collect();
    // The list is limited to 1 MiB: a short frame per preset lets 2000 of them in.
    let mut published = fixture::publish(&long);
    for e in &mut published.index.presets {
        e.frame.truncate(6 * 8);
    }
    on.net.put(&published);
    let ui = on.ui();
    let made = ui.get_made();
    ui.invoke_empty_clicked();
    on.run();
    render();
    assert_eq!(ui.get_count(), "2000 presets");
    assert!(ui.get_made() - made <= 24, "{} cards", ui.get_made() - made);
    // End makes the last card, which did not exist, and it has the focus: Up then steps from it.
    go_to(&on.c, Screen::Lighting);
    go_to(&on.c, Screen::Presets);
    settle();
    for (key, name) in [(Key::End, "Long 1999"), (Key::LeftArrow, "Long 1998")] {
        press_key(&on.c.window, key);
        settle();
        press_key(&on.c.window, Key::Return);
        on.c.pump();
        assert_eq!(on.detail().get_title(), name);
        press_key(&on.c.window, Key::Escape);
        on.c.pump();
        settle();
    }
    assert!(
        ui.get_made() - made <= 150,
        "{} cards",
        ui.get_made() - made
    );
    shot("presets-online-long-dark");
}
