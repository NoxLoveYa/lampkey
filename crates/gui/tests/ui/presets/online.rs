//! The presets other people shared: a fake GitHub, with jobs that run when the test lets them.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use effects::{Compositor, KeyGrid};
use gui::{
    MatchUi, PickerUi, PresetUi, PresetsShow, PresetsUi, Screen, SettingsUi,
    app::LookState,
    online::{Backend, Env, Msg},
};
use led_core::{
    KeyEvent, KeyId, KeyState,
    ipc::Request,
    preset::{Preset, PresetId},
    preset_builtin::BUILTIN_COUNT,
    preset_index::{Index, frame_hex},
};
use slint::{ComponentHandle, Model as _, platform::Key};

use super::{
    changes_the_keyboard,
    samples::{SHARED, board, card, card_line, card_of, go_to, on_board, open},
};
use crate::support::{
    advance,
    catalog::{
        self as fixture, DAWN, FakeNet, INDEX_URL, NUMPAD_GLOW, Published, SUNRISE, TIDE, TWILIGHT,
        file_url,
    },
    daemon::{Ctx, paint_keys},
    error, go, nav, press_key, render, settle, shot, shot_both,
};

type Jobs = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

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
    /// The Presets page in the first run of the app.
    pub fn start() -> Self {
        let net = Arc::new(FakeNet::default());
        let mut published = fixture::publish(&[SUNRISE, NUMPAD_GLOW, TIDE, TWILIGHT, DAWN]);
        for entry in &mut published.index.presets {
            entry.frame = picture(&published.files[&entry.id.to_string()]);
        }
        net.put(&published);
        let clock = Rc::new(Cell::new(1_800_000_000));
        Self::on(on_board("60he-plus-ansi", &[]), net, published, clock)
    }

    fn on(c: Ctx, net: Arc<FakeNet>, published: Published, clock: Rc<Cell<u64>>) -> Self {
        let on = Self {
            c,
            net,
            published,
            jobs: Rc::default(),
            inbox: Arc::default(),
            clock,
        };
        on.enable();
        go_to(&on.c, Screen::Presets);
        on
    }

    /// The next run of the app on the same computer.
    fn next_run(&self) -> Self {
        let c = Ctx::with_host(self.c.host.clone());
        {
            let mut fake = c.fake.borrow_mut();
            fake.layout = board("60he-plus-ansi");
            fake.devices = crate::support::daemon::devices();
        }
        c.pump();
        Self::on(
            c,
            self.net.clone(),
            fixture::publish(&[]),
            self.clock.clone(),
        )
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

    /// The shared presets, after a yes.
    fn listed() -> Self {
        let on = Self::start();
        on.ui().invoke_answered(true);
        on.run();
        on.ui().invoke_whose_picked(SHARED);
        on
    }

    /// A yes to a list of 1000: of what is built in, with other names and in other colours of the same length.
    pub fn list_a_thousand(&self) {
        let builtin = led_core::preset_builtin::builtin();
        let made: Vec<(String, String)> = (0..1000)
            .map(|i| {
                let (_, json) = &builtin[i * 7 % builtin.len()];
                let mut preset = Preset::parse(json, 64 * 1024).unwrap();
                preset.name = format!("Shared {i:04}");
                preset.meta.author = Some(format!("person {}", i % 90));
                let id = format!("{}/shared-{i:04}", preset.kind.as_str());
                (id, preset.to_json().unwrap())
            })
            .collect();
        let made: Vec<_> = made.iter().map(|(i, j)| (i.as_str(), j.as_str())).collect();
        let mut published = fixture::publish(&made);
        for entry in &mut published.index.presets {
            // The keys of a 60 % keyboard: 1000 whole pictures would not fit the limit of the list.
            entry.frame = picture(&published.files[&entry.id.to_string()]);
            entry.frame.truncate(6 * 61);
        }
        self.net.put(&published);
        self.ui().invoke_answered(true);
        self.run();
    }

    /// In the folder of the computer, so that the next run finds it.
    fn dir(&self) -> std::path::PathBuf {
        self.c.host.dir.path().join("online-presets")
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
        card_of(&self.c, name).action_enabled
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

/// The question of the network: until a yes the app makes no request at all, whatever is opened or pressed.
#[test]
fn nothing_is_requested_before_a_yes() {
    let on = Online::start();
    let ui = on.ui();
    let quiet = |what: &str| {
        settle();
        on.run();
        assert_eq!(on.net.total(), 0, "{what}");
    };
    quiet("the page");
    assert!(ui.get_ask());
    assert_eq!(ui.get_show(), PresetsShow::Cards, "the others are there");
    assert_eq!(ui.get_total(), BUILTIN_COUNT as i32);
    shot_both("presets-ask", &on.c.window);
    crate::support::resize(900, 600);
    shot_both("presets-ask-900x600", &on.c.window);
    crate::support::resize(crate::support::WIDTH, crate::support::HEIGHT);
    ui.invoke_refresh();
    quiet("F5");
    ui.invoke_whose_picked(SHARED);
    assert!(!ui.get_ask() && !ui.get_filterable());
    assert_eq!(ui.get_empty_title(), "Presets that other people shared");
    assert_eq!(ui.get_empty_main(), "Show them");
    quiet("the page of the shared ones");
    shot_both("presets-ask-shared", &on.c.window);
    ui.invoke_refresh();
    quiet("F5 there");
    open(&on.c, "effect/candy");
    on.detail().invoke_step(1);
    quiet("a preset");
    go_to(&on.c, Screen::Settings);
    quiet("Settings");

    // No is remembered, and the question does not come back; the page of the shared ones still offers it.
    go_to(&on.c, Screen::Presets);
    ui.invoke_whose_picked(0);
    ui.invoke_answered(false);
    assert!(!ui.get_ask());
    quiet("No thanks");
    let next = on.next_run();
    settle();
    next.run();
    assert_eq!(on.net.total(), 0, "nor in the next run");
    assert!(!next.ui().get_ask());
    next.ui().invoke_whose_picked(SHARED);
    assert_eq!(next.ui().get_empty_main(), "Show them");
}

#[test]
fn a_yes_holds_and_the_list_is_fetched_when_the_page_opens_and_it_is_old() {
    let on = Online::start();
    let ui = on.ui();
    ui.invoke_answered(true);
    assert_eq!(on.net.total(), 0, "the request is the worker's");
    assert_eq!(ui.get_band(), "Getting the list of shared presets");
    assert_eq!(ui.get_band_action(), "Stop");
    ui.invoke_whose_picked(SHARED);
    assert_eq!(ui.get_show(), PresetsShow::Waiting);
    shot_both("presets-waiting", &on.c.window);

    // Stop holds until it is asked for again, and is no "No".
    ui.invoke_band_clicked();
    on.run();
    assert_eq!(ui.get_empty_main(), "Get them");
    assert_eq!(ui.get_total(), 0, "the late answer is ignored");
    let before = on.net.count(INDEX_URL);
    ui.invoke_empty_clicked();
    on.run();
    assert_eq!(on.net.count(INDEX_URL), before + 1);
    let names = ["Dawn", "Numpad glow", "Sunrise", "Tide", "Twilight"];
    assert_eq!(on.c.app.preset_card_names(), names);
    for name in names {
        assert_eq!(on.state(name), "Idle", "no file was fetched");
    }
    assert_eq!(ui.get_count(), "5 presets");
    assert!(ui.get_band().is_empty());
    assert_eq!(card_line(&on.c, "Sunrise"), "by kiko");
    assert_eq!(card_line(&on.c, "Numpad glow"), "2 keys don't fit");
    shot_both("presets-shared", &on.c.window);
    ui.invoke_whose_picked(0);
    assert_eq!(ui.get_total(), BUILTIN_COUNT as i32 + 5, "one wall");
    crate::support::resize(1920, 1080);
    shot_both("presets-1920x1080", &on.c.window);
    crate::support::resize(crate::support::WIDTH, crate::support::HEIGHT);
    settle();

    // While it is fresh it is not fetched again; an hour later it is, once, and the page says nothing of it. Other
    // screens and the page of one preset never ask.
    let asked = on.net.count(INDEX_URL);
    let since = |on: &Online| on.net.count(INDEX_URL) - asked;
    let visit = |on: &Online| {
        go_to(&on.c, Screen::Lighting);
        go_to(&on.c, Screen::Presets);
        assert!(on.ui().get_band().is_empty());
        on.run();
        since(on)
    };
    assert_eq!(visit(&on), 0);
    on.later(HOUR + 1);
    go_to(&on.c, Screen::Lighting);
    open(&on.c, "effect/candy");
    on.run();
    assert_eq!(since(&on), 0);
    assert_eq!(visit(&on), 1);
    assert_eq!(visit(&on), 1);

    // The next run has the answer and the list; Settings has a switch for it.
    let next = on.next_run();
    next.run();
    assert_eq!(since(&on), 1, "the list is fresh");
    assert_eq!(next.ui().get_total(), BUILTIN_COUNT as i32 + 5);
    let settings = next.c.window.global::<SettingsUi>();
    go_to(&next.c, Screen::Settings);
    assert!(settings.get_shared());
    shot_both("settings-online", &next.c.window);
    settings.invoke_shared_toggled(false);
    assert!(!settings.get_shared());
    go_to(&next.c, Screen::Presets);
    next.later(3 * HOUR);
    next.ui().invoke_refresh();
    next.run();
    assert_eq!(since(&on), 1);
    assert_eq!(
        next.ui().get_total(),
        BUILTIN_COUNT as i32,
        "kept, not shown"
    );
}

/// New presets come in above: what is in view stays there, and so does the focus.
#[test]
fn a_new_list_does_not_move_what_is_in_view() {
    let on = Online::listed();
    let ui = on.ui();
    ui.invoke_whose_picked(0);
    settle();
    for _ in 0..9 {
        press_key(&on.c.window, Key::DownArrow);
    }
    press_key(&on.c.window, Key::RightArrow);
    settle();
    let focused = || on.c.app.preset_card_names()[ui.get_stop() as usize].clone();
    let (name, place) = (focused(), ui.get_place());
    assert!(ui.get_held() && place < -194.0, "{place}");
    let mut published = fixture::publish(&[SUNRISE, NUMPAD_GLOW, TIDE, TWILIGHT, DAWN]);
    for entry in &mut published.index.presets {
        entry.added = Some("2027-01-10".into());
    }
    on.net.put(&published);
    ui.invoke_refresh();
    on.run();
    settle();
    assert_eq!(on.c.app.preset_card_names()[0], "Dawn");
    assert_eq!(focused(), name);
    assert!(ui.get_held());
    let rows = (ui.get_place() - place) / ui.get_step();
    assert_eq!(rows, -1.0, "five more: a row of four, and one");
    press_key(&on.c.window, Key::Return);
    on.c.pump();
    assert_eq!(on.detail().get_title(), name.as_str());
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
    assert_eq!(
        (ui.get_by().as_str(), ui.get_by_count().as_str()),
        ("kiko", "5 presets")
    );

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
    let next = on.next_run();
    open(&next.c, &format!("online/effect/{}", name.to_lowercase()));
    settle();
    next.run();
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
    assert_eq!(card_line(&on.c, "Twilight"), "Needs a connection");
    assert_eq!(ui.get_band_action(), "Try again");
    assert_eq!(on.c.app.preset_card_names().len(), 5);
    assert!(!on.button_works("Twilight"));
    settle();
    shot_both("presets-offline", &on.c.window);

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

/// Without a network the kept list is there at once, and says how old it is.
#[test]
fn a_kept_list_shows_at_once_in_the_next_run() {
    let on = Online::listed();
    on.net.set_offline(true);
    on.later(3 * HOUR);
    let next = on.next_run();
    next.ui().invoke_whose_picked(SHARED);
    assert_eq!(next.c.app.preset_card_names().len(), 5);
    assert_eq!(next.ui().get_band(), "", "the refresh is silent");
    next.run();
    let band = next.ui().get_band();
    assert!(band.ends_with("from your last visit, 3 h ago."), "{band}");
    next.ui().invoke_whose_picked(1);
    assert_eq!(next.ui().get_band(), "", "Lampkey's own need no network");
}

/// The files in the cache are read on a worker when something needs them, not all at start: the entry is listed at
/// once from the index, and gets its preset when its card comes into view or the picker opens.
#[test]
fn the_downloaded_presets_are_read_when_they_are_needed() {
    let on = Online::listed();
    on.use_card("Sunrise");
    on.run();
    assert_eq!(on.state("Sunrise"), "Ready");
    // The shared ones have no day in this list: they stand far below what is in view of "All".
    let next = on.next_run();
    next.run();
    assert_eq!(next.state("Sunrise"), "Cached");
    next.ui().invoke_whose_picked(SHARED);
    next.run();
    assert_eq!(next.state("Sunrise"), "Ready");

    let third = on.next_run();
    third.run();
    assert_eq!(third.state("Sunrise"), "Cached");
    go(&third.c.window, Screen::Picker);
    third.run();
    assert_eq!(third.state("Sunrise"), "Ready");
}

/// A no holds for what is on the disk too: nothing shared is listed, opened or offered, and a damaged file in the
/// cache is not fetched again.
#[test]
fn consent_taken_back_leaves_the_cache_alone() {
    let on = Online::listed();
    for name in ["Tide", "Twilight"] {
        on.use_card(name);
        on.run();
    }
    let tide = id("effect/tide");
    let sha = &on.published.index.find(&tide).unwrap().sha256;
    let file = on.dir().join("files").join(format!("{sha}.json"));
    std::fs::write(file, "damaged").unwrap();

    let next = on.next_run();
    next.run();
    go_to(&next.c, Screen::Settings);
    next.c
        .window
        .global::<SettingsUi>()
        .invoke_shared_toggled(false);
    let asked = on.net.total();
    let opened = next.c.app.open_preset("online/effect/tide");
    next.detail().invoke_sub_clicked();
    settle();
    next.run();
    assert_eq!(on.net.total(), asked, "a request without a yes");
    assert!(!opened);

    go_to(&next.c, Screen::Presets);
    next.run();
    assert_eq!(next.ui().get_total(), BUILTIN_COUNT as i32);
    go(&next.c.window, Screen::Picker);
    next.run();
    settle();
    let picker = next.c.window.global::<PickerUi>();
    picker.invoke_pick_tab(1);
    for role in 0..4 {
        picker.invoke_pick_chip(role);
        settle();
        for card in picker.get_cards().iter() {
            assert!(
                card.name != "Twilight" && card.name != "Tide",
                "{}",
                card.name
            );
        }
    }
    assert_eq!(on.net.total(), asked);
}

/// "Fits my keyboard" places the keys of every preset: over several passes, so that no frame waits for all of them.
#[test]
fn fits_my_keyboard_over_a_thousand_takes_more_than_one_pass() {
    let on = Online::start();
    // Every other one paints a key of the numpad, which a 60 % keyboard lacks.
    let made: Vec<(String, String)> = (0..1000)
        .map(|i| {
            let other = if i % 2 == 0 { "KeyA" } else { "Numpad1" };
            let json = format!(
                r##"{{ "schema": 2, "kind": "effect", "name": "Keys {i:04}",
  "layout": {{ "id": "wooting/two-he-iso" }}, "brightness": 1.0,
  "layers": [ {{ "effect": {{ "type": "paint", "keys": {{ "KeyW": "#ffffff", "{other}": "#ffffff" }} }} }} ] }}"##
            );
            (format!("effect/keys-{i:04}"), json)
        })
        .collect();
    let made: Vec<_> = made.iter().map(|(i, j)| (i.as_str(), j.as_str())).collect();
    let mut published = fixture::publish(&made);
    for entry in &mut published.index.presets {
        entry.frame.truncate(6 * 8);
    }
    on.net.put(&published);
    let ui = on.ui();
    ui.invoke_answered(true);
    on.run();
    ui.invoke_whose_picked(SHARED);
    assert_eq!(ui.get_total(), 1000);

    ui.invoke_fits_toggled();
    assert!(ui.get_total() <= 100, "one pass placed {}", ui.get_total());
    assert_eq!(ui.get_show(), PresetsShow::Cards, "not \"nothing matches\"");
    for _ in 0..2000 {
        if ui.get_total() == 500 {
            break;
        }
        advance(20);
        slint::platform::update_timers_and_animations();
    }
    assert_eq!(ui.get_total(), 500);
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
    assert_eq!(card_line(&on.c, "Twilight"), "Damaged. Try again later");
    assert!(!on.button_works("Twilight"));

    // Its page tries again, and the button there puts it on the keyboard when the file is good.
    on.net.serve(&file_url("effect/twilight"), good);
    open(&on.c, "online/effect/twilight");
    page.invoke_main_clicked();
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
    on.ui().invoke_answered(true);
    on.run();
    let dawn = card_of(&on.c, "Dawn");
    assert_eq!(
        (dawn.line.as_str(), dawn.action.as_str()),
        ("Needs Lampkey 9.4", "Update")
    );
    // The button leads to the newer Lampkey, and the keyboard stays as it is.
    on.use_card("Dawn");
    assert!(!changes_the_keyboard(&on.run()));
    assert!(on.c.host.links.borrow()[0].ends_with("/releases/latest"));
    open(&on.c, "online/effect/dawn");
    let page = on.detail();
    assert!(!page.get_save_shown() && !page.get_try_shown());
    assert_eq!(page.get_main(), "Get Lampkey 9.4");
    assert_eq!(
        (page.get_fit_label().as_str(), page.get_fit().as_str()),
        ("Needs", "Lampkey 9.4")
    );
    assert!(
        page.get_sub()
            .starts_with("Made with Lampkey 9.4. You have ")
    );
    page.invoke_main_clicked();
    assert_eq!(on.c.host.links.borrow().len(), 2);
    assert!(!changes_the_keyboard(&on.run()));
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
    assert_eq!(ui.get_empty_title(), "Nobody has shared one yet");
    assert!(ui.get_band().is_empty());
    assert_eq!(ui.get_empty_main(), "Share a look");
    settle();
    shot_both("presets-nobody-yet", &on.c.window);
    go_to(&on.c, Screen::Lighting);
    go_to(&on.c, Screen::Presets);
    on.run();
    assert_eq!(ui.get_empty_title(), "Nobody has shared one yet");

    // No network, then a list this app cannot read, then a good one.
    on.net.set_offline(true);
    ui.invoke_refresh();
    on.run();
    assert_eq!(ui.get_empty_title(), "Can't reach GitHub");
    assert_eq!(ui.get_empty_main(), "Try again");
    settle();
    shot_both("presets-no-connection", &on.c.window);
    on.net.set_offline(false);
    on.net.serve(INDEX_URL, b"<html>".to_vec());
    ui.invoke_empty_clicked();
    on.run();
    assert_eq!(
        ui.get_empty_title(),
        "The list of shared presets can't be read"
    );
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

impl Online {
    /// The list again, saying that `name` is by someone else than its file says: the id and the hash stay.
    fn relabel(&self, name: &str) {
        let mut index = self.published.index.clone();
        let entry = index.presets.iter_mut().find(|e| e.name == name).unwrap();
        entry.author = Some("someone else".into());
        self.net
            .serve(INDEX_URL, index.to_json().unwrap().into_bytes());
    }

    /// Runs the next job and keeps its answer back.
    fn held_answer(&self) -> Msg {
        self.next_job().expect("a job is queued")();
        let answer = self.inbox.lock().unwrap().pop_back();
        answer.expect("the job answered")
    }
}

/// A preset in memory passed the check against one entry of the list: another entry has not seen it.
#[test]
fn a_preset_in_memory_is_checked_again_when_its_entry_changes() {
    let on = Online::listed();
    for name in ["Tide", "Twilight"] {
        on.use_card(name);
        on.run();
        assert_eq!(on.state(name), "Ready");
    }
    on.relabel("Tide");
    on.ui().invoke_refresh();
    on.run();
    assert_ne!(on.state("Tide"), "Ready");
    assert_eq!(on.state("Twilight"), "Ready", "its entry is the same");
}

#[test]
fn a_cached_file_read_for_an_older_entry_is_not_taken() {
    let on = Online::listed();
    on.use_card("Sunrise");
    on.run();
    let next = on.next_run();
    next.run();
    assert_eq!(next.state("Sunrise"), "Cached");
    next.ui().invoke_whose_picked(SHARED);
    let late = next.held_answer();
    assert!(matches!(late, Msg::Cached(_)), "{late:?}");
    on.relabel("Sunrise");
    next.ui().invoke_refresh();
    next.run();
    next.c.app.online_msg(late);
    assert_ne!(next.state("Sunrise"), "Ready");
}

#[test]
fn a_download_for_an_older_entry_is_not_taken() {
    let on = Online::listed();
    open(&on.c, "online/effect/twilight");
    settle();
    let late = on.held_answer();
    assert!(matches!(late, Msg::Downloaded { .. }), "{late:?}");
    on.relabel("Twilight");
    on.ui().invoke_refresh();
    on.run();
    on.c.app.online_msg(late);
    assert_ne!(on.state("Twilight"), "Ready");
}

/// The file that keeps the answer.
#[cfg(windows)]
fn answer_file(on: &Online) -> std::path::PathBuf {
    on.c.host.dir.path().join("data").join("shared-presets.txt")
}

#[cfg(windows)]
fn take_the_yes_back(on: &Online) {
    go_to(&on.c, Screen::Settings);
    let settings = on.c.window.global::<SettingsUi>();
    settings.invoke_shared_toggled(false);
    assert!(!settings.get_shared());
}

/// The yes on the disk must not count again after a restart.
#[cfg(windows)]
#[test]
fn a_no_that_cannot_be_written_takes_the_old_yes_away() {
    let on = Online::listed();
    let file = answer_file(&on);
    let mut locked = std::fs::metadata(&file).unwrap().permissions();
    locked.set_readonly(true);
    std::fs::set_permissions(&file, locked).unwrap();
    assert!(std::fs::write(&file, "no").is_err());
    take_the_yes_back(&on);
    let next = on.next_run();
    next.run();
    assert!(next.ui().get_ask(), "it is asked again");
    assert_eq!(next.ui().get_total(), BUILTIN_COUNT as i32);
}

/// Held by another program so that it can be read, and neither written nor deleted.
#[cfg(windows)]
#[test]
fn a_no_that_cannot_be_kept_is_said_and_holds_until_the_app_closes() {
    use std::os::windows::fs::OpenOptionsExt as _;
    const SHARE_READ: u32 = 1;
    let on = Online::listed();
    let file = answer_file(&on);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(&file)
        .unwrap();
    assert!(std::fs::remove_file(&file).is_err());
    take_the_yes_back(&on);
    assert_eq!(
        error(&on.c.window),
        "Couldn't save your no. Next time, turn Shared presets off again in Settings."
    );
    let asked = on.net.total();
    on.later(2 * HOUR);
    go_to(&on.c, Screen::Presets);
    on.ui().invoke_refresh();
    on.run();
    assert_eq!(on.net.total(), asked);
    on.ui().invoke_whose_picked(0);
    assert_eq!(on.ui().get_total(), BUILTIN_COUNT as i32);
    drop(held);
}

/// The list the repository publishes can be read, and what of it is built in is not shown twice.
#[test]
fn a_built_in_preset_of_the_list_is_there_once() {
    let on = Online::start();
    let list = concat!(env!("CARGO_MANIFEST_DIR"), "/../../presets/index.json");
    let json = std::fs::read_to_string(list).unwrap();
    let mut index = Index::parse(&json).unwrap();
    index
        .presets
        .retain(|e| e.id == id("effect/candy") || e.id == id("profile/aurora"));
    on.net
        .serve(INDEX_URL, index.to_json().unwrap().into_bytes());
    on.ui().invoke_answered(true);
    on.run();
    assert_eq!(on.ui().get_band(), "");
    assert_eq!(on.ui().get_total(), BUILTIN_COUNT as i32);
    on.ui().invoke_whose_picked(SHARED);
    assert_eq!(on.ui().get_empty_title(), "Nobody has shared one yet");
    on.ui().invoke_empty_other_clicked();
    assert_eq!(on.ui().get_total(), BUILTIN_COUNT as i32, "Lampkey's own");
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
    ui.invoke_whose_picked(SHARED);
    let made = ui.get_made();
    ui.invoke_answered(true);
    on.run();
    render();
    settle();
    assert_eq!(ui.get_count(), "2000 presets");
    assert!(ui.get_made() - made <= 24, "{} cards", ui.get_made() - made);
    assert!(ui.get_cards().row_count() <= 24);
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
    shot("presets-long-end-dark");
}
