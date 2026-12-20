//! The Online group of the Presets view, inside the one test of `shots.rs` (a process can set the Slint platform
//! once): a fake GitHub, jobs that run when the test lets them, and the shots of the library, a download under way
//! and the offline banner. Included with `#[path]`; `use super::*` is the harness of `shots.rs`.
#![allow(clippy::too_many_lines)]

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use gui::{
    Mapping, PresetRow,
    online::{Backend, Env, Msg},
};

use super::*;

#[path = "online_fixture.rs"]
mod fixture;

use fixture::{DAWN, FakeNet, INDEX_URL, NUMPAD_GLOW, SUNRISE, TIDE, TWILIGHT, file_url};

type Jobs = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

struct Online<'a> {
    c: &'a Ctx,
    jobs: Jobs,
    inbox: Arc<Mutex<VecDeque<Msg>>>,
}

impl Online<'_> {
    /// Runs the waiting jobs, delivers what they report, and answers the daemon, until nothing is left. Returns what
    /// the GUI asked the daemon.
    fn run(&self) -> Vec<Request> {
        let mut asked = Vec::new();
        loop {
            let mut moved = false;
            loop {
                let job = self.jobs.borrow_mut().pop_front();
                let Some(job) = job else { break };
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
}

fn row(pm: &PresetsModel<'_>, name: &str) -> PresetRow {
    pm.get_rows()
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no row named {name}"))
}

/// Scrolls the list to the row, the way the arrow keys do.
fn reveal(pm: &PresetsModel<'_>, name: &str) {
    let place = pm.get_rows().iter().position(|r| r.name == name).unwrap();
    pm.invoke_request_focus(place as i32, row(pm, name).key);
    settle();
}

fn key(k: slint::platform::Key) -> String {
    SharedString::from(k).to_string()
}

/// One frame: layout runs on a draw, and the list makes the rows it shows then.
fn render() {
    let adapter = adapter();
    adapter.window().request_redraw();
    let size = adapter.size();
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(size.width, size.height);
    adapter.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), size.width as usize);
    });
}

fn select(pm: &PresetsModel<'_>, name: &str) {
    pm.invoke_select(row(pm, name).key);
}

pub fn run(c: &Ctx, files: &Path) {
    let (window, app) = (&c.window, &c.app);
    let model = c.model();
    let pm = window.global::<PresetsModel>();
    let map = window.global::<Mapping>();

    let net = Arc::new(FakeNet::default());
    let published = fixture::publish(&[SUNRISE, NUMPAD_GLOW, TIDE, TWILIGHT, DAWN]);
    net.put(&published);
    let dir = files.join("online-presets");
    let _ = std::fs::remove_dir_all(&dir);
    let jobs: Jobs = Rc::default();
    let inbox: Arc<Mutex<VecDeque<Msg>>> = Arc::default();
    let clock = Rc::new(Cell::new(1_800_000_000u64));
    let (queue, deferred, tick) = (inbox.clone(), jobs.clone(), clock.clone());
    app.enable_online(Env::new(
        Backend::new(
            net.clone(),
            dir,
            INDEX_URL.into(),
            fixture::FILES_URL.into(),
        ),
        Arc::new(move |msg| queue.lock().unwrap().push_back(msg)),
        Box::new(move |job| deferred.borrow_mut().push_back(job)),
        Box::new(move || tick.get()),
    ));
    let on = Online { c, jobs, inbox };
    let id = |s: &str| s.parse::<led_core::preset::PresetId>().unwrap();
    let before = c.draft();

    // ---- Opening the view asks for the list, once, on a worker ----
    assert_eq!(net.total(), 0, "nothing is asked before the view opens");
    model.set_screen(Screen::Presets);
    c.pump();
    assert_eq!(
        net.total(),
        0,
        "the request is the worker's, and it has not run"
    );
    assert_eq!(pm.get_online_age(), "Updating the online list…");
    on.run();
    assert_eq!(net.count(INDEX_URL), 1);
    assert_eq!(pm.get_online_age(), "Online list updated just now");
    let rows: Vec<String> = pm.get_rows().iter().map(|r| r.name.to_string()).collect();
    assert_eq!(
        rows[rows.len() - 5..],
        ["Dawn", "Numpad glow", "Tide", "Twilight", "Sunrise"],
        "the Online group follows Yours: {rows:?}"
    );
    assert_eq!(row(&pm, "Dawn").heading, "ONLINE  5");
    assert_eq!(row(&pm, "Sunrise").sub, "Profile · 2 layers · by kiko");
    assert_eq!(row(&pm, "Numpad glow").warn, "2 keys to map");
    assert!(row(&pm, "Numpad glow").sub.ends_with("by kiko"));
    assert!(
        row(&pm, "Tide").thumb.size().width > 0,
        "the thumbnail is the frame of the index"
    );
    assert!(app.online_states().iter().all(|s| s.ends_with("Idle")));

    // ---- A row that stays selected downloads; arrowing past one does not ----
    select(&pm, "Sunrise");
    select(&pm, "Dawn");
    settle();
    assert_eq!(net.total(), 1, "the dwell only queues the job");
    let states = app.online_states().join(" | ");
    assert!(
        states.contains("Dawn: Downloading(0)") && states.contains("Sunrise: Idle"),
        "{states}"
    );
    assert_eq!(row(&pm, "Dawn").progress, 0);
    assert_eq!(pm.get_title(), "Dawn");
    assert_eq!(pm.get_chip(), "Online");
    assert_eq!(pm.get_note(), "Downloading…");
    app.online_msg(Msg::Progress {
        round: 0,
        id: id("effect/dawn"),
        pct: 40,
    });
    assert_eq!(row(&pm, "Dawn").progress, 40);
    reveal(&pm, "Dawn");
    shot_both("presets-online-downloading", &model);
    on.run();
    assert_eq!(net.count(&file_url("effect/dawn")), 1);
    assert_eq!(
        net.count(&file_url("profile/sunrise")),
        0,
        "a row passed over is not fetched"
    );
    assert_eq!(row(&pm, "Dawn").state, "✓ Downloaded");
    assert_eq!(row(&pm, "Dawn").progress, -1);
    // The gallery's Presets tab lists what was downloaded, not what the index only names.
    // Gallery rows are grouped by effect (a heading opens each group), downloaded ones before the built-in ones.
    let gallery: Vec<(String, String)> = pm
        .get_gallery_rows()
        .iter()
        .map(|r| (r.name.to_string(), r.heading.to_string()))
        .collect();
    let dawn = gallery
        .iter()
        .position(|(name, _)| name == "Dawn")
        .expect("the downloaded Dawn is listed");
    let group = gallery[..=dawn]
        .iter()
        .rev()
        .find(|(_, heading)| !heading.is_empty())
        .expect("a group heading opens the rows");
    assert!(
        group.1.starts_with("STATIC COLOR"),
        "Dawn is in the group of its effect: {group:?}"
    );
    for name in ["Tide", "Twilight", "Numpad glow"] {
        assert!(
            gallery.iter().all(|(n, _)| n != name),
            "{name} is only named by the index: not listed"
        );
    }
    reveal(&pm, "Dawn");
    shot_both("presets-online-library", &model);

    // ---- Add of a row that is not here downloads it first ----
    select(&pm, "Sunrise");
    pm.invoke_add();
    assert!(pm.get_can_add(), "Add is there before the file is");
    let log = on.run();
    let json = log
        .iter()
        .find_map(|r| match r {
            Request::ImportProfile { json } => Some(json.clone()),
            _ => None,
        })
        .expect("the downloaded profile preset is added");
    assert!(json.contains("Sunrise"), "{json}");
    assert_eq!(net.count(&file_url("profile/sunrise")), 1);

    // ---- A preset with keys the keyboard lacks asks where they go; Cancel adds nothing ----
    let before_map = c.draft();
    select(&pm, "Numpad glow");
    pm.invoke_add();
    on.run();
    assert!(
        map.get_open(),
        "the mapping window opens for the downloaded preset"
    );
    assert!(
        map.get_title().contains("Numpad glow"),
        "{}",
        map.get_title()
    );
    assert!(map.get_can_apply());
    shot("presets-online-mapping-dark");
    map.invoke_cancel();
    c.pump();
    assert!(!map.get_open());
    assert_eq!(c.draft(), before_map, "Cancel adds nothing");
    assert_eq!(model.get_screen(), Screen::Presets);
    // Apply adds the layer with the keys the person placed.
    pm.invoke_add();
    c.pump();
    assert!(map.get_open());
    map.invoke_apply();
    c.pump();
    let mapped = c.draft();
    assert_eq!(mapped.layers.len(), before_map.layers.len() + 1);
    assert!(
        (1..=3).contains(&paint_keys(&mapped, 0)),
        "the mapped layer paints the keys that fit"
    );
    assert_eq!(model.get_screen(), Screen::Lighting);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // ---- The list is not fetched again while it is fresh, and is when it is an hour old ----
    model.set_screen(Screen::Presets);
    on.run();
    assert_eq!(
        net.count(INDEX_URL),
        1,
        "a fresh list is not asked for again"
    );
    model.set_screen(Screen::Lighting);
    c.pump();
    clock.set(clock.get() + 3_601);
    model.set_screen(Screen::Presets);
    on.run();
    assert_eq!(net.count(INDEX_URL), 2, "an hour old: asked once");
    assert_eq!(pm.get_online_age(), "Online list updated just now");

    // ---- Try of a row that is not here downloads it, then shows it on the keyboard ----
    select(&pm, "Tide");
    pm.invoke_try_on();
    let log = on.run();
    assert!(Ctx::previews(&log).last().is_some(), "{log:?}");
    assert!(pm.get_trying());
    assert_eq!(pm.get_trying_name(), "Tide");
    pm.invoke_try_stop();
    on.run();

    // ---- Offline: the cached list stays, downloaded rows work, the rest wait ----
    clock.set(clock.get() + 2 * 86_400 + 5);
    net.set_offline(true);
    pm.invoke_online_refresh();
    on.run();
    assert_eq!(pm.get_online_banner_subject(), "Can't reach GitHub.");
    assert_eq!(
        pm.get_online_banner_message(),
        "Online presets are the list from 2 days ago. Downloaded ones still work."
    );
    assert_eq!(pm.get_online_age(), "Online list updated 2 days ago");
    assert!(
        row(&pm, "Twilight").sub.starts_with("Breathing"),
        "{}",
        row(&pm, "Twilight").sub
    );
    select(&pm, "Twilight");
    settle();
    on.run();
    assert_eq!(
        net.count(&file_url("effect/twilight")),
        0,
        "offline is known: no request for a row"
    );
    assert_eq!(pm.get_note(), "Not downloaded yet");
    assert!(
        !pm.get_can_add() && !pm.get_can_try(),
        "an undownloaded row cannot be added offline"
    );
    pm.invoke_add();
    on.run();
    assert_eq!(
        net.count(&file_url("effect/twilight")),
        0,
        "Add offline asks nothing"
    );
    reveal(&pm, "Twilight");
    shot_both("presets-online-offline", &model);
    select(&pm, "Tide");
    assert!(pm.get_can_add(), "a downloaded row still works offline");

    // Leaving the view cancels: a refresh that was queued is ignored when it answers.
    net.set_offline(false);
    pm.invoke_online_refresh();
    model.set_screen(Screen::Lighting);
    c.pump();
    on.run();
    assert_eq!(
        pm.get_online_banner_subject(),
        "Can't reach GitHub.",
        "the late answer is ignored"
    );

    // ---- Leaving the view during a download: what the worker reports later is ignored ----
    net.serve(&file_url("effect/twilight"), b"not a preset".to_vec());
    model.set_screen(Screen::Presets);
    on.run();
    select(&pm, "Twilight");
    settle();
    let states = app.online_states().join(" | ");
    assert!(states.contains("Twilight: Downloading(0)"), "{states}");
    model.set_screen(Screen::Lighting);
    c.pump();
    on.run();
    let states = app.online_states().join(" | ");
    assert!(states.contains("Twilight: Idle"), "{states}");

    // ---- A damaged file is a state of its row, in plain words; Add tries again ----
    select(&pm, "Twilight");
    let good = published.files["effect/twilight"].clone();
    let bad = String::from_utf8(good.clone())
        .unwrap()
        .replacen("Twilight", "Twilighc", 1);
    net.serve(&file_url("effect/twilight"), bad.into_bytes());
    model.set_screen(Screen::Presets);
    on.run();
    assert!(
        pm.get_online_banner_subject().is_empty(),
        "the list came back"
    );
    assert_eq!(row(&pm, "Twilight").state, "Damaged");
    assert_eq!(pm.get_note(), "This preset is damaged. Try again later.");
    net.serve(&file_url("effect/twilight"), good);
    pm.invoke_add();
    on.run();
    assert_eq!(
        model.get_screen(),
        Screen::Lighting,
        "the second try downloaded and added it"
    );
    assert_eq!(c.draft().layers.len(), before.layers.len() + 1);
    model.invoke_revert_profile();
    c.pump();
    model.set_screen(Screen::Presets);
    on.run();
    // ---- No list at all: a quiet note when the server has none, and a retry when there is no network ----
    net.missing(INDEX_URL);
    pm.invoke_online_refresh();
    on.run();
    assert_eq!(pm.get_online_heading(), "ONLINE  0");
    assert_eq!(pm.get_online_note(), "No online presets yet.");
    assert!(
        pm.get_online_banner_subject().is_empty(),
        "a 404 is not an error"
    );
    // The 404 forgot the cached list: coming back to the view does not bring it back.
    model.set_screen(Screen::Lighting);
    c.pump();
    model.set_screen(Screen::Presets);
    on.run();
    assert_eq!(pm.get_online_heading(), "ONLINE  0");
    net.set_offline(true);
    pm.invoke_online_refresh();
    on.run();
    assert_eq!(pm.get_online_note(), "Online presets need a connection");
    assert!(pm.get_online_retry());
    shot_both("presets-online-none", &model);
    // Retry asks again. F5 runs the same callback, but a key event cannot reach the view's KeyScope headless (no
    // focus), so only the callback is exercised.
    net.set_offline(false);
    net.put(&published);
    pm.invoke_online_refresh();
    assert!(!on.jobs.borrow().is_empty(), "a refresh is queued");
    on.run();
    assert!(pm.get_online_heading().is_empty());
    assert_eq!(
        row(&pm, "Tide").state,
        "",
        "the 404 emptied the cache: the downloads went with it"
    );

    // ---- A file that comes back after a refresh listed another one under its id is dropped ----
    let stored = |sha: &str| {
        files
            .join("online-presets")
            .join("files")
            .join(format!("{sha}.json"))
            .exists()
    };
    let new_twilight = TWILIGHT.1.replacen("#ff7a45", "#ff7a46", 1);
    let changed = fixture::publish(&[
        SUNRISE,
        NUMPAD_GLOW,
        TIDE,
        (TWILIGHT.0, &new_twilight),
        DAWN,
    ]);
    let sha_of = |p: &fixture::Published| {
        p.index
            .presets
            .iter()
            .find(|e| e.id == id(TWILIGHT.0))
            .map(|e| e.sha256.clone())
            .unwrap()
    };
    let (old_sha, new_sha) = (sha_of(&published), sha_of(&changed));
    assert_ne!(old_sha, new_sha);
    select(&pm, "Twilight");
    settle();
    assert!(
        app.online_states()
            .join(" | ")
            .contains("Twilight: Downloading(0)")
    );
    // The download runs and answers, but the answer is not delivered yet.
    let job = on
        .jobs
        .borrow_mut()
        .pop_front()
        .expect("the download is queued");
    job();
    let late = on
        .inbox
        .lock()
        .unwrap()
        .pop_back()
        .expect("the download answered");
    assert!(matches!(late, Msg::Downloaded { .. }), "{late:?}");
    // The list is refreshed meanwhile and lists another file under the id.
    net.put(&changed);
    pm.invoke_online_refresh();
    on.run();
    // Now the old answer arrives.
    app.online_msg(late);
    let states = app.online_states().join(" | ");
    assert!(states.contains("Twilight: Idle"), "{states}");
    assert_ne!(row(&pm, "Twilight").state, "✓ Downloaded");
    assert!(!stored(&new_sha), "nothing is kept under the new hash");
    assert!(!stored(&old_sha), "the old file went with the old list");
    // The row may be asked again, and gets the new file.
    settle();
    on.run();
    assert_eq!(row(&pm, "Twilight").state, "✓ Downloaded");
    assert!(stored(&new_sha) && !stored(&old_sha));

    // ---- ↑ and ↓ go from row to row: a group heading is not one ----
    let selected_after = |name: &str, key: &str| {
        reveal(&pm, name);
        render();
        press_text(window, key);
        settle();
        render();
        pm.get_title().to_string()
    };
    assert_eq!(
        selected_after("Movement keys", &key(slint::platform::Key::DownArrow)),
        "Dawn",
        "↓ from the last Built in row lands on the first Online row, not on the heading"
    );
    assert_eq!(
        selected_after("Dawn", &key(slint::platform::Key::UpArrow)),
        "Movement keys"
    );

    // ---- A long Online list makes a screenful of rows, not all of them ----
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
    let long_refs: Vec<(&str, &str)> = long.iter().map(|(i, j)| (i.as_str(), j.as_str())).collect();
    // The index is limited to 1 MiB: a short frame per entry lets 2000 of them in.
    let mut long_published = fixture::publish(&long_refs);
    for e in &mut long_published.index.presets {
        e.frame.truncate(6 * 8);
    }
    net.put(&long_published);
    let built = pm.get_rows_built();
    let started = std::time::Instant::now();
    pm.invoke_online_refresh();
    on.run();
    render();
    let took = started.elapsed();
    assert_eq!(pm.get_rows().row_count(), 33 + 2000);
    let made = pm.get_rows_built() - built;
    assert!(made <= 40, "{made} row items were made for 2033 rows");
    eprintln!("2000 online rows: list refreshed and drawn in {took:?}, {made} row items made");
    // Debug builds and a busy machine: a generous bound, far under what 2000 row items would take.
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    // End jumps to the last row, which did not exist: it is made, selected and has the focus (↑ then steps from it).
    reveal(&pm, "Long 0000");
    render();
    press_text(window, &key(slint::platform::Key::End));
    settle();
    render();
    assert_eq!(pm.get_title(), "Long 1999");
    press_text(window, &key(slint::platform::Key::UpArrow));
    settle();
    render();
    assert_eq!(
        pm.get_title(),
        "Long 1998",
        "the row that End scrolled to has the focus"
    );
    assert!(
        pm.get_rows_built() - built <= 100,
        "{}",
        pm.get_rows_built() - built
    );
    shot("presets-online-long-dark");
    model.set_screen(Screen::Lighting);
    c.pump();
}
