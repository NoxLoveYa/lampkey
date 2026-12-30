//! What the shell does for every area: the timer, the stage, the covers, Esc and the messages. The window is real and
//! off-screen; the daemon only listens.

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use led_core::{
    BoardProfile, DeviceId, EffectKind, KeyId, Layer,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, Event},
    ipc::Request,
};
use slint::{
    ComponentHandle, Model as _, PhysicalSize,
    platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

use super::{
    App, SendFn,
    covers::{Art, CoverSpec},
    shell::Lasting,
    stage::{Source, StageView},
};
use crate::{
    CoverGroup, Covers, KeyboardPage, KeyboardUi, MainWindow, Screen, Shell, Stage,
    client::Incoming, draw::Framing, host::Host, sample, thumbs,
};

thread_local! {
    static CLOCK_MS: Cell<u64> = const { Cell::new(0) };
    static ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct OffScreen;

impl Platform for OffScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        ADAPTER.with(|a| *a.borrow_mut() = Some(adapter.clone()));
        Ok(adapter)
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(CLOCK_MS.get())
    }
}

#[derive(Default)]
struct Computer {
    reduced_motion: Cell<bool>,
    /// Milliseconds that pass between two looks at the clock at the same time of the timers.
    slow: Cell<u64>,
    /// That time, and the looks at it so far.
    looks: Cell<(u64, u64)>,
}

impl Host for Computer {
    fn pick_open(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn open_folder(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn data_dir(&self) -> Option<PathBuf> {
        None
    }
    fn presets_dir(&self) -> Option<PathBuf> {
        None
    }
    fn open_url(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn copy_text(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn autostart(&self) -> Option<bool> {
        None
    }
    fn set_autostart(&self, _: bool) -> io::Result<()> {
        Ok(())
    }
    fn reduced_motion(&self) -> bool {
        self.reduced_motion.get()
    }
    fn monotonic_ms(&self) -> u64 {
        // On a slow machine time passes between the looks at the clock within one tick.
        let (at, looks) = self.looks.get();
        let looks = if at == CLOCK_MS.get() { looks + 1 } else { 0 };
        self.looks.set((CLOCK_MS.get(), looks));
        CLOCK_MS.get() + looks * self.slow.get()
    }
}

/// The window on Settings, where nothing moves.
fn open() -> (MainWindow, Rc<App>, Rc<Computer>) {
    open_with(Rc::new(|_, _| {}))
}

/// The same, with what stands for the daemon.
fn open_with(send: SendFn) -> (MainWindow, Rc<App>, Rc<Computer>) {
    slint::platform::set_platform(Box::new(OffScreen)).expect("each test has its own thread");
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    ADAPTER.with(|a| {
        let a = a.borrow();
        a.as_ref().unwrap().set_size(PhysicalSize::new(1100, 700));
    });
    let host = Rc::new(Computer::default());
    let app = App::new(&window, send, host.clone());
    app.go(Screen::Settings);
    pass(100);
    (window, app, host)
}

/// Lets time pass in steps of 10 ms.
fn pass(ms: u64) {
    for _ in 0..ms / 10 {
        CLOCK_MS.set(CLOCK_MS.get() + 10);
        slint::platform::update_timers_and_animations();
    }
}

fn layers(kind: EffectKind) -> Vec<Layer> {
    vec![thumbs::demo_layer(kind)]
}

fn plays(kind: EffectKind) -> StageView {
    StageView {
        source: Source::Layers {
            layout: Rc::new(sample::ansi_60(false)),
            layers: layers(kind),
        },
        ..StageView::default()
    }
}

/// Puts a stage of the size at 1100x700 on the screen that is open.
fn show_stage(window: &MainWindow, app: &App, view: StageView) {
    app.stage.borrow_mut().instead = Some(view);
    let screen = app.state.borrow().screen;
    window
        .global::<Stage<'_>>()
        .invoke_resized(screen, 1100, 470, 90, 8);
}

#[test]
fn the_timer_runs_only_while_the_stage_moves() {
    let (window, app, host) = open();
    assert!(!app.is_moving(), "nothing moves on Settings");

    show_stage(&window, &app, plays(EffectKind::Wave));
    assert_eq!(app.stage_unit(), Some(60));
    assert!(app.is_moving());
    let played = app.clock.get();
    pass(330);
    assert!(app.clock.get() > played);

    // Each thing that stops it, and that it goes on after.
    app.set_window_visible(false);
    assert!(!app.is_moving(), "nobody sees the window");
    app.set_window_visible(true);
    assert!(app.is_moving());

    window.global::<Shell<'_>>().invoke_veiled(true);
    assert!(!app.is_moving(), "a dialog lies over it");
    window.global::<Shell<'_>>().invoke_veiled(false);
    assert!(app.is_moving());

    host.reduced_motion.set(true);
    app.refresh_reduced_motion();
    assert!(!app.is_moving(), "reduce motion");
    host.reduced_motion.set(false);
    app.refresh_reduced_motion();
    assert!(app.is_moving());

    let paused = StageView {
        paused: true,
        ..plays(EffectKind::Wave)
    };
    show_stage(&window, &app, paused);
    assert!(!app.is_moving(), "paused");

    show_stage(&window, &app, plays(EffectKind::Static));
    assert!(!app.is_moving(), "a still look needs no frames");
    show_stage(&window, &app, plays(EffectKind::Wave));
    assert!(app.is_moving());
    app.stage.borrow_mut().instead = None;
    app.go(Screen::About);
    assert!(!app.is_moving(), "the screen with the stage is gone");
}

#[test]
fn a_cover_is_drawn_when_it_is_seen_and_moves_only_when_it_may() {
    let (window, app, _) = open();
    app.go(Screen::Presets);
    let covers = window.global::<Covers<'_>>();
    let group = CoverGroup::Presets;
    let card = |kind| CoverSpec {
        layout: None,
        art: Art::Layers(layers(kind)),
        framing: Framing::Full,
    };
    app.set_covers(
        group,
        vec![card(EffectKind::Wave), card(EffectKind::Static)],
    );
    let pictures = app.cover_pictures(group);
    let drawn = |i| pictures.row_data(i).unwrap().size().width > 0;
    assert_eq!(pictures.row_count(), 2);
    covers.invoke_sized(group.name().into(), 270, 172);
    assert!(
        !app.covers_wait() && !app.covers_move(),
        "no card is in view"
    );

    covers.invoke_seen(group.name().into(), 1, true);
    pass(100);
    assert!(drawn(1) && !drawn(0), "only the one in view");
    assert!(
        !app.covers_wait() && !app.covers_move(),
        "a still cover rests"
    );
    covers.invoke_seen(group.name().into(), 0, true);
    pass(100);
    assert!(drawn(0));
    assert!(app.covers_move() && app.is_moving());

    // The list is another one: what is there already stays.
    app.set_covers(
        group,
        vec![card(EffectKind::Static), card(EffectKind::Wave)],
    );
    assert!(drawn(0) && drawn(1));

    app.go(Screen::About);
    pass(100);
    assert!(!app.is_moving(), "the cards are gone with their screen");

    // Out of sight nothing is drawn, so a picture that is there after a reorder moved with its card.
    let kinds = [EffectKind::Breathing, EffectKind::Wave, EffectKind::Static];
    app.set_covers(group, kinds.map(card).into());
    assert!(!drawn(0) && drawn(1) && drawn(2));

    // The cards of the strip wait for the pointer.
    app.go(Screen::Looks);
    app.go(Screen::Lighting);
    let strip = CoverGroup::StripPresets;
    app.set_covers(strip, vec![card(EffectKind::Wave)]);
    covers.invoke_sized(strip.name().into(), 164, 84);
    covers.invoke_seen(strip.name().into(), 0, true);
    pass(100);
    assert!(!app.covers_move());
    covers.invoke_hovered(strip.name().into(), 0, true);
    assert!(app.covers_move());
    covers.invoke_hovered(strip.name().into(), 0, false);
    assert!(!app.covers_move());
}

#[test]
fn over_budget_the_cards_get_fewer_frames_but_at_least_five_a_second() {
    let (window, app, host) = open();
    app.go(Screen::Presets);
    let covers = window.global::<Covers<'_>>();
    let group = CoverGroup::Presets;
    let card = || CoverSpec {
        layout: None,
        art: Art::Layers(layers(EffectKind::Wave)),
        framing: Framing::Full,
    };
    app.set_covers(group, (0..9).map(|_| card()).collect());
    covers.invoke_sized(group.name().into(), 270, 172);
    for i in 0..9 {
        covers.invoke_seen(group.name().into(), i, true);
    }
    pass(500);
    let pictures = app.cover_pictures(group);
    let bytes = |i| {
        let picture = pictures.row_data(i).unwrap().to_rgb8().unwrap();
        picture.as_bytes().to_vec()
    };
    // Frames drawn in two seconds, and the longest a card waited for one, in ticks.
    let run = || {
        let mut last: Vec<_> = (0..9).map(|i| (bytes(i), 0)).collect();
        let (mut frames, mut longest) = (0, 0);
        for tick in 1..=60 {
            CLOCK_MS.set(CLOCK_MS.get() + 33);
            slint::platform::update_timers_and_animations();
            for (i, (seen, at)) in last.iter_mut().enumerate() {
                let now = bytes(i);
                if *seen != now {
                    longest = longest.max(tick - *at);
                    (*seen, *at, frames) = (now, tick, frames + 1);
                }
            }
        }
        (frames, longest)
    };
    let (quick, _) = run();
    host.slow.set(3);
    let (slow, longest) = run();
    assert!(slow < quick * 3 / 4, "{slow} of {quick} frames");
    assert!(longest * 33 <= 200, "a card waited {longest} ticks");
}

#[test]
fn the_marks_and_the_pointer_of_the_stage() {
    let (window, app, _) = open();
    let view = StageView {
        interactive: true,
        selected: vec![KeyId::KeyA],
        bright: Some(vec![KeyId::KeyA]),
        ..plays(EffectKind::Static)
    };
    show_stage(&window, &app, view);
    let stage = window.global::<Stage<'_>>();
    assert!(stage.get_interactive());
    assert_eq!(
        stage.get_keys().row_count(),
        sample::ansi_60(false).keys.len()
    );
    assert_eq!(app.stage_key((0.5, 0.5)), Some(KeyId::Backquote));
    assert_eq!(app.stage_key((-1.0, 0.5)), None);
    // The pointer and the arrows are drawn; a view that takes no input forgets both.
    let picture = || stage.get_picture().to_rgb8().unwrap().as_bytes().to_vec();
    let rest = picture();
    stage.invoke_pointer_move(0.5, 0.5, false);
    let hovered = picture();
    assert!(hovered != rest);
    stage.invoke_pointer_leave();
    assert!(picture() == rest);
    stage.invoke_arrow(3);
    assert!(picture() != rest, "the keyboard cursor");
    show_stage(&window, &app, plays(EffectKind::Static));
    assert!(!stage.get_interactive());
    assert_eq!(app.stage.borrow().cursor(), None);
}

#[test]
fn held_keys_look_pressed_on_the_picture_of_the_keyboard_itself() {
    let (window, app, _) = open();
    let stage = window.global::<Stage<'_>>();
    let picture = || stage.get_picture().to_rgb8().unwrap().as_bytes().to_vec();
    let hold = |keys: &[KeyId]| {
        app.state.borrow_mut().down = keys.iter().copied().collect();
        app.draw_stage();
    };
    let live = StageView {
        source: Source::Live,
        ..StageView::default()
    };
    show_stage(&window, &app, live);
    let rest = picture();
    hold(&[KeyId::KeyA]);
    assert!(picture() != rest);
    hold(&[]);
    assert!(picture() == rest);
    // A preview of other layers is not the keyboard.
    show_stage(&window, &app, plays(EffectKind::Static));
    let rest = picture();
    hold(&[KeyId::KeyA]);
    assert!(picture() == rest);
}

#[test]
fn the_keys_the_user_has_set_are_labelled_on_the_live_picture_and_not_in_the_layout() {
    let asked: Rc<RefCell<usize>> = Rc::default();
    let heard = asked.clone();
    let (window, app, _) = open_with(Rc::new(move |request, _| {
        if matches!(request, Request::ShowLabels { .. }) {
            *heard.borrow_mut() += 1;
        }
    }));
    let asked = || std::mem::take(&mut *asked.borrow_mut());
    let stage = window.global::<Stage<'_>>();
    let picture = || stage.get_picture().to_rgb8().unwrap().as_bytes().to_vec();
    let (mine, other) = (DeviceId("mine".into()), DeviceId("other".into()));
    let layout = sample::ansi_60(false);
    {
        let mut s = app.state.borrow_mut();
        s.selected = Some(mine.clone());
        s.layout = Some(layout.clone());
    }
    let live = StageView {
        source: Source::Live,
        ..StageView::default()
    };
    show_stage(&window, &app, live);
    app.draw_stage();
    assert_eq!(asked(), 1, "once, as it comes to be shown");
    let own = picture();
    let tell = |device: &DeviceId| {
        app.handle(Incoming::Event(Event::Labels {
            device: device.clone(),
            labels: [(KeyId::CapsLock, "Mute".to_owned())].into(),
            profile: None,
        }));
    };
    tell(&other);
    assert!(picture() == own, "another keyboard's");
    tell(&mine);
    assert!(picture() != own);
    // The layout check, the calibration and the switches draw this one.
    assert!(app.state.borrow().layout.as_ref() == Some(&layout));
    app.window_focused();
    assert_eq!(asked(), 1, "back from another program");

    // A minimised window shows nothing, so nothing is asked.
    app.set_window_visible(false);
    app.window_focused();
    assert_eq!(asked(), 0);
    app.set_window_visible(true);
    assert_eq!(asked(), 1);
}

fn keyboard(id: &str) -> DeviceEntry {
    DeviceEntry {
        id: DeviceId(id.into()),
        provider: "wooting-rgb".into(),
        name: id.into(),
        usb: (0x31E3, 0x1340),
        status: DeviceStatus::Ready,
        layout: Some(DeviceLayout {
            id: "sample-60-ansi".into(),
            status: led_core::LayoutStatus::Exact,
            verified: true,
            choices: Vec::new(),
        }),
        caps: None,
        sdk_offer: None,
        switch: None,
    }
}

#[test]
fn a_profile_message_lasts_five_seconds_and_belongs_to_the_keyboard_on_show() {
    let (window, app, _) = open();
    let ui = window.global::<KeyboardUi<'_>>();
    let shell = window.global::<Shell<'_>>();
    let told = || ui.get_profile_open();
    let timed = || app.state.borrow().keyboard.profile_timer.running();
    app.devices_listed(vec![keyboard("Mine"), keyboard("Other")]);
    app.go(Screen::Lighting);

    let on = |device: &str, id, name: &str| {
        let profile = BoardProfile {
            id,
            name: name.into(),
            socd: true,
            tachyon: id > 0,
            ..BoardProfile::default()
        };
        app.handle(Incoming::Event(Event::Labels {
            device: DeviceId(device.into()),
            labels: Default::default(),
            profile: Some(profile),
        }));
    };

    on("Mine", 0, "Work");
    assert!(!told(), "the first one since it is shown is no news");
    assert_eq!(ui.get_button_text(), "Mine \u{b7} Work");
    assert!(!ui.get_tachyon());
    on("Mine", 1, "Setas");
    assert!(told() && ui.get_tachyon());
    assert_eq!(ui.get_profile_name(), "Setas");
    assert_eq!(
        ui.get_profile_facts(),
        "Saved in Wootility: SOCD \u{b7} Tachyon"
    );
    assert_eq!(ui.get_button_text(), "Mine \u{b7} Setas");
    pass(4900);
    assert!(told());
    pass(200);
    assert!(!told(), "five seconds");

    // The row after the keyboards in the menu tells it again.
    let row = ui.get_button_rows().row_data(2).unwrap();
    assert_eq!(row.text, "Profile: Setas");
    ui.invoke_button_picked(2);
    assert!(told());

    // A dialog ends it, and nothing is said over one, nor over a layout check.
    shell.invoke_veiled(true);
    assert!(!told() && !timed());
    on("Mine", 2, "Racing");
    assert!(!told());
    shell.invoke_veiled(false);
    app.set_page(KeyboardPage::Check);
    on("Mine", 1, "Setas");
    assert!(!told());
    app.set_page(KeyboardPage::Setup);

    // The keyboard can no longer say which profile it is on: the message about it goes with it.
    on("Mine", 0, "Work");
    assert!(told());
    app.handle(Incoming::Event(Event::Labels {
        device: DeviceId("Mine".into()),
        labels: Default::default(),
        profile: None,
    }));
    assert!(!told() && !timed());

    // Another keyboard: the message and what was known of the one before are gone.
    on("Mine", 2, "Racing");
    assert!(told());
    app.select_device(&DeviceId("Other".into()));
    assert!(!told());
    app.refresh_stage();
    assert_eq!(ui.get_button_text(), "Other");
    assert!(!ui.get_tachyon());
    on("Mine", 1, "Setas");
    assert_eq!(ui.get_button_text(), "Other", "not the one on show");
    on("Other", 0, "Work");
    assert!(!told(), "no news of a keyboard just shown");

    // A minimised window, and a board that goes.
    on("Other", 1, "Setas");
    assert!(told());
    app.set_window_visible(false);
    assert!(!told());
    app.set_window_visible(true);
    on("Other", 2, "Racing");
    assert!(!told());
    on("Other", 0, "Work");
    assert!(told());
    let mut gone = keyboard("Other");
    gone.status = DeviceStatus::Disconnected;
    app.handle(Incoming::Event(Event::DeviceChanged(gone)));
    assert!(!told());
}

#[test]
fn the_board_behind_a_dialog_takes_a_new_theme_and_nothing_else() {
    let (window, app, _) = open();
    let stage = window.global::<Stage<'_>>();
    let picture = || stage.get_picture().to_rgb8().unwrap().as_bytes().to_vec();
    show_stage(
        &window,
        &app,
        StageView {
            source: Source::Live,
            ..StageView::default()
        },
    );
    window.global::<Shell<'_>>().invoke_veiled(true);
    let before = picture();
    app.state.borrow_mut().down = [KeyId::KeyA].into();
    app.draw_stage();
    assert!(picture() == before, "it rests");
    let tokens = window.global::<crate::Tokens<'_>>();
    tokens.set_dark(!tokens.get_dark());
    pass(50);
    assert!(picture() != before, "the new theme");
    // The window changes its size while the dialog is open.
    let screen = app.state.borrow().screen;
    stage.invoke_resized(screen, 900, 400, 90, 8);
    assert_eq!(stage.get_picture().size().width, 900, "the new size");
}

#[test]
fn a_message_keeps_its_button_until_it_is_too_late() {
    let (window, app, _) = open();
    let shell = window.global::<Shell<'_>>();
    let done = Rc::new(Cell::new(0));
    let count = || {
        let done = done.clone();
        move |_: &App| done.set(done.get() + 1)
    };
    let shown = || (shell.get_toast_open(), shell.get_toast_text().to_string());

    app.toast("Copied");
    pass(4_900);
    assert_eq!(shown(), (true, "Copied".into()));
    pass(200);
    assert!(!shell.get_toast_open(), "5 s");

    app.toast_with("Deleted Work", "Undo", count());
    assert_eq!(shell.get_toast_action(), "Undo");
    pass(7_900);
    assert!(shell.get_toast_open());
    shell.invoke_toast_clicked();
    assert_eq!(done.get(), 1);
    assert!(!shell.get_toast_open());
    shell.invoke_toast_clicked();
    assert_eq!(done.get(), 1, "one press, one undo");

    // An error comes at once and gives the Undo back.
    app.toast_with("Deleted Work", "Undo", count());
    app.show_error("Can't write to the disk");
    assert!(shell.get_toast_error());
    app.dismiss_error();
    assert_eq!(shown(), (true, "Deleted Work".into()));
    // News does not hide an error, nor take away the Undo that waits behind it.
    app.show_error("Can't write to the disk");
    app.toast("Copied");
    assert!(shell.get_toast_error());
    pass(8_100);
    assert_eq!(shown(), (true, "Deleted Work".into()));
    assert_eq!(shell.get_toast_action(), "Undo");
    pass(8_100);
    assert!(!shell.get_toast_open());
    // With no Undo waiting, the news comes after the error.
    app.show_error("Can't write to the disk");
    app.toast("Copied");
    assert!(shell.get_toast_error());
    pass(8_100);
    assert_eq!(shown(), (true, "Copied".into()));
    pass(5_100);
    assert!(!shell.get_toast_open());

    // The next edit takes the Undo of the last one away, and only that.
    app.toast_undo_edit("Removed a colour", count());
    app.edited(true);
    assert!(!shell.get_toast_open());
    app.toast_with("Deleted Work", "Undo", count());
    app.edited(true);
    assert!(shell.get_toast_open());

    // The "Undo" of a switch change and that of an edit end only their own.
    let (board, other) = (DeviceId("d1".into()), DeviceId("d2".into()));
    app.toast_undo_edit("Removed a colour", count());
    app.drop_switch_undo(&board);
    assert_eq!(shown(), (true, "Removed a colour".into()));
    app.toast("Copied");
    app.toast_undo_switch(board.clone(), "G: Lekker L60", count());
    app.edited(true);
    app.drop_switch_undo(&other);
    assert_eq!(shown(), (true, "G: Lekker L60".into()));
    app.drop_switch_undo(&board);
    assert!(!shell.get_toast_open(), "the plain message does not return");
    app.toast_with("Deleted Work", "Undo", count());
    app.drop_switch_undo(&board);
    assert_eq!(shown(), (true, "Deleted Work".into()));

    // A message that stays: others go over it and it comes back, until its cause is gone or "Close".
    app.show_lasting(Lasting::DraftsNotWritten, "Not on disk");
    assert_eq!(
        shell.get_toast_action(),
        "Undo",
        "the Undo is not taken away"
    );
    pass(8_100);
    assert_eq!(shown(), (true, "Not on disk".into()));
    app.dismiss_error();
    app.toast("Copied");
    assert_eq!(shown(), (true, "Copied".into()));
    pass(5_100);
    assert_eq!(shown(), (true, "Not on disk".into()));
    app.end_lasting(Lasting::DraftsNotWritten);
    assert!(!shell.get_toast_open());
    app.show_lasting(Lasting::DraftsUnreadable, "Unreadable");
    pass(60_000);
    assert_eq!(shell.get_toast_action(), "Close");
    shell.invoke_toast_clicked();
    assert!(!shell.get_toast_open());
}

#[test]
fn the_lines_above_the_screens_keep_their_order_and_the_update_line_comes_and_goes() {
    let (window, app, _) = open();
    let texts = || -> Vec<String> {
        let lines = window.get_lines();
        lines.iter().map(|line| line.text.into()).collect()
    };

    app.notices.update(&window, "2 updates".into());
    app.notice_restart("Restart");
    assert_eq!(texts(), ["Restart", "2 updates"]);
    app.notices.update(&window, "1 update".into());
    assert_eq!(texts(), ["Restart", "1 update"]);
    app.notices.update(&window, "".into());
    app.notices.update(&window, "".into());
    assert_eq!(texts(), ["Restart"]);
}
