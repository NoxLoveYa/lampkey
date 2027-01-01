//! The UI-thread controller: owns the daemon's view of the world (devices, the layout and frame of the
//! selected keyboard, the profiles and the draft of the active one, the settings, the selection, the open
//! dialogs), turns daemon messages into Slint models and Slint callbacks into requests.
//!
//! Everything here runs on the UI thread. Requests go out through `SendFn` (the client's writer thread, see
//! `client.rs`) and replies and events come back through [`App::handle`] via `invoke_from_event_loop`, so no
//! call here ever waits on the daemon. The screens live in `ui/`. Here, `area` lists the parts of the window and
//! what the shell asks them; `shell` (screens, Esc, messages), `stage` (the large keyboard), `covers` (the small ones),
//! `motion` (the one timer) and `edit` (the draft) serve them all; every other file belongs to one area. How a screen
//! is built is in `ui/README.md`.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
};

use led_core::{
    BoardProfile, DeviceId, Frame, KeyId, Layout, ProfileId, Settings,
    device::{DeviceEntry, Event, Topic},
    ipc::{Request, Response},
    profile::ProfileSummary,
};
use slint::{ComponentHandle, Model as _, Timer, VecModel};

use crate::{
    MainWindow, Screen,
    client::Incoming,
    draft::Draft,
    host::Host,
    look::{self, Session},
    preview::{FrameGate, Outbox},
    selection::Selection,
};

mod area;
mod calibrate;
mod card_menu;
mod check;
mod covers;
pub use covers::CoverGroup;
mod customise;
mod devices;
mod edit;
mod effects;
mod keys;
mod layer_presets;
mod layers;
mod lighting;
mod looks;
pub use looks::{Head, LookRow, LookState, Trouble};
mod mapping;
pub use mapping::{Fitted, MapRequest, Target as MapTarget};
mod motion;
mod notices;
pub(crate) use notices::only_restart;
mod online;
mod paint;
mod presets;
mod preview;
mod sdk;
mod session;
mod settings;
mod share;
mod shell;
mod stage;
mod switches;
#[cfg(test)]
mod tests;
mod update;

/// Edits of the draft coalesce into one `PreviewProfile` per tick (about one display frame).
const PREVIEW_TICK: Duration = Duration::from_millis(16);
/// A slider of Settings sends its value once it has rested this long.
const SETTINGS_TICK: Duration = Duration::from_millis(150);
/// What a request was for, so its reply can be interpreted. The client hands it back with the reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Subscribe,
    Unsubscribe,
    /// `ShowLabels`.
    Labels,
    ListDevices,
    /// The layout in use of the device.
    Layout(DeviceId),
    /// `GetFrame`, with the paint count when it was sent (`State::paint_gen`).
    Frame(DeviceId, u64),
    /// `GetFrame` for the eyedropper: the colour of this key in the look, without what the daemon lays over it.
    Pick(DeviceId, KeyId),
    SetOverride(DeviceId),
    CheckStart(DeviceId),
    CheckAnswer(DeviceId),
    /// A layout the check draws: `(device, layout id)`.
    CheckLayout(DeviceId, String),
    CheckCancel,
    /// A request of `look::Session`: looks, drafts and the preset in use.
    Look(look::Tag),
    /// A copy of a look being made.
    Duplicate,
    Import,
    /// The plain profile of a profile preset.
    AddPreset,
    GetSettings,
    SetSettings,
    /// `SetLight`: the light of the keyboards, off or on.
    SetLight,
    /// A request of the vendor SDK flow (`sdk.rs`): its job and which step it was.
    Sdk(crate::sdk::machine::JobId, crate::sdk::machine::Step),
    /// `SetSwitch` (`switches.rs`).
    SetSwitch(DeviceId),
    /// The layout the per-key switch dialog draws.
    SwitchLayout(DeviceId),
    /// The layout the calibration dialog draws and finds its blocks on.
    CalLayout(DeviceId),
    /// `ShowCalibration`: the lit pattern of the calibration dialog.
    CalShow(DeviceId),
    /// `EndCalibration`: the keyboard goes back to the profile.
    CalEnd(DeviceId),
    /// A request of the area of a screen, with a number of its own: the answer goes to `Area::replied`.
    Ask(Screen, u64),
}

impl Tag {
    /// For the inline error: "Couldn't {this}: {the daemon's words}".
    fn describe(&self) -> &'static str {
        match self {
            Tag::Subscribe | Tag::Unsubscribe => "watch for changes",
            Tag::Labels => "read the labels of the keys",
            Tag::ListDevices => "list the keyboards",
            Tag::Layout(_) | Tag::CheckLayout(..) | Tag::SwitchLayout(_) | Tag::CalLayout(_) => {
                "load the keyboard layout"
            }
            Tag::CalShow(_) | Tag::CalEnd(_) => "calibrate the switch colour",
            Tag::SetSwitch(_) => "change the switch correction",
            Tag::Frame(..) | Tag::Pick(..) => "read the key colours",
            Tag::SetOverride(_) => "change the layout",
            Tag::CheckStart(_) | Tag::CheckAnswer(_) | Tag::CheckCancel => "run the layout check",
            Tag::Look(_) => "change the look",
            Tag::Duplicate => "duplicate the look",
            Tag::Import => "import the look",
            Tag::AddPreset => "add the preset",
            Tag::GetSettings => "read the settings",
            Tag::SetSettings => "save the settings",
            Tag::SetLight => "switch the light",
            Tag::Sdk(..) => "change the lighting driver",
            Tag::Ask(..) => "do that",
        }
    }

    /// A request the user's own action made (not the GUI's reads): its success clears an old error.
    fn is_user_action(&self) -> bool {
        matches!(
            self,
            Tag::Look(
                look::Tag::Use { .. }
                    | look::Tag::Preview(_)
                    | look::Tag::Revert
                    | look::Tag::Make(_)
                    | look::Tag::Save(_)
                    | look::Tag::Delete(_)
                    | look::Tag::Rename(..)
            ) | Tag::Duplicate
                | Tag::Import
                | Tag::AddPreset
                | Tag::SetSettings
                | Tag::SetLight
                | Tag::SetOverride(_)
                | Tag::SetSwitch(_)
        )
    }
}

/// Queues a request for the daemon; never blocks.
pub type SendFn = Rc<dyn Fn(Request, Tag)>;

pub(crate) struct State {
    pub devices: Vec<DeviceEntry>,
    pub selected: Option<DeviceId>,
    /// The light of the keyboards is switched off (`Event::Light`).
    pub light_off: bool,
    /// Layout and colors of the selected device. The frame is what the stage shows: the daemon's preview frames
    /// while Lighting is open, corrected at once by the brush.
    pub layout: Option<Layout>,
    pub frame: Option<Frame>,
    /// The window draws from a layout; false once it was told there is no keyboard.
    pub has_keyboard: bool,
    /// Bumped by every local edit; a `GetFrame` answer from before it is stale and dropped.
    pub paint_gen: u64,
    pub selection: Selection,
    pub pointer: (f32, f32),
    pub check: Option<check::Check>,
    /// Choosing the keys of a preset, while that is open.
    pub mapping: Option<mapping::Session>,
    /// True once the winit hook reports physical keys; the text fallback then stays quiet.
    pub physical_keys: bool,

    // Looks and the draft.
    pub session: Session,
    /// My looks, as the session lists them (`session.rs`).
    pub profiles: Vec<ProfileSummary>,
    /// The profile on the keyboard: a look, or a preset in use.
    pub active: Option<ProfileId>,
    /// The editable copy of what is on the keyboard; `None` until the daemon answered.
    pub draft: Option<Draft>,
    pub apply_live: bool,
    /// An edit waiting for its tick.
    pub outbox: Outbox,
    pub gate: FrameGate,
    /// Keys physically down (from `Event::Preview`).
    pub down: BTreeSet<KeyId>,
    pub screen: Screen,
    pub window_visible: bool,
    pub preview_on: bool,
    /// The keyboard the daemon was last asked to label: the one whose picture the stage shows live.
    pub labels_of: Option<DeviceId>,
    /// What stands on its keys where the user has set them to something else than their caps say (`Event::Labels`).
    /// Drawn over the live picture, never written into `layout`: the other pictures show the caps' own labels.
    pub labels: BTreeMap<KeyId, String>,
    /// The profile it is on, as far as it told (`Event::Labels` too).
    pub profile: Option<BoardProfile>,
    /// The number of the last profile it told since it was shown: another one is news.
    pub profile_seen: Option<u32>,
    /// The stage is frozen: the daemon's preview frames are ignored (the keyboard keeps its lighting).
    pub preview_paused: bool,
    pub shell: shell::ShellState,
    pub card_menu: card_menu::CardMenuState,

    // What one area alone remembers.
    pub lighting: lighting::LightingState,
    pub customise: customise::CustomiseState,
    pub keys: keys::KeysState,
    pub layers: layers::LayersState,
    pub paint: paint::PaintState,
    pub effects: effects::PickerState,
    pub looks: looks::LooksState,
    pub share: share::ShareState,
    /// The areas `presets` and `preset`; `match` has `mapping`.
    pub presets: presets::PresetsState,
    /// With `check` and the controllers `switches` and `sdk` of `App`.
    pub keyboard: devices::KeyboardState,

    pub settings: Settings,
}

pub struct App {
    pub(crate) me: std::rc::Weak<App>,
    pub(crate) window: slint::Weak<MainWindow>,
    pub(crate) send: SendFn,
    pub(crate) host: Rc<dyn Host>,
    pub(crate) state: RefCell<State>,
    /// The kit at work in the window: the frame and the message at the bottom.
    kit: nuk::Kit,
    /// The board whose switch change the newest button of a message undoes, if it is one of those.
    switch_undo: RefCell<Option<DeviceId>>,
    notices: notices::Notices,
    /// The vendor SDK flow; `None` until `enable_sdk`.
    pub(crate) sdk: RefCell<Option<sdk::SdkCtl>>,
    /// The update of the app; `None` until `enable_update`.
    pub(crate) update: RefCell<Option<update::UpdateCtl>>,
    /// The switch picker and per-key dialog; `None` until `enable_switches`.
    pub(crate) switches: RefCell<Option<switches::SwitchCtl>>,
    /// The online presets' workers; `None` until `enable_online`.
    pub(crate) online: RefCell<Option<online::Ctl>>,
    pub(crate) preset_models: presets::Models,
    pub(crate) preview_timer: Timer,
    pub(crate) draft_timer: Timer,
    pub(crate) settings_timer: Timer,
    pub(crate) stage: RefCell<stage::StageState>,
    pub(crate) covers: RefCell<covers::CoverState>,
    pub(crate) motion_timer: Timer,
    /// The time the pictures have played; it stands still while nothing may move.
    pub(crate) clock: Cell<Duration>,
    pub(crate) last_tick: Cell<Duration>,
    pub(crate) ticks: Cell<u32>,
}

/// Writes `next` into `model`, touching only the rows that differ.
pub(crate) fn sync_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, next: Vec<T>) {
    // Never `set_vec`: it makes every row anew, and the card with the focus would go with the rest.
    while model.row_count() > next.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, row) in next.into_iter().enumerate() {
        match model.row_data(i) {
            None => model.push(row),
            Some(old) if old != row => model.set_row_data(i, row),
            Some(_) => {}
        }
    }
}

/// The screens of Presets.
pub(crate) fn shows_presets(screen: Screen) -> bool {
    matches!(screen, Screen::Presets | Screen::Preset | Screen::Match)
}

impl App {
    /// The kit's hold on the window, for the events `src/lib.rs` watches.
    pub(crate) fn kit(&self) -> &nuk::Kit {
        &self.kit
    }

    /// Builds the controller for `window`, lets every area wire its callbacks and asks the daemon for
    /// the keyboards, the profiles and the settings.
    pub fn new(window: &MainWindow, send: SendFn, host: Rc<dyn Host>) -> Rc<App> {
        // Every desktop has a data folder; without one the drafts must still not land in the working folder.
        let data = host
            .data_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("lampkey"));
        let app = Rc::new_cyclic(|me| App {
            me: me.clone(),
            window: window.as_weak(),
            send,
            host,
            kit: nuk::attach(window),
            switch_undo: RefCell::default(),
            notices: notices::Notices::new(window),
            state: RefCell::new(State {
                devices: Vec::new(),
                selected: None,
                light_off: false,
                layout: None,
                frame: None,
                has_keyboard: false,
                paint_gen: 0,
                selection: Selection::default(),
                pointer: (0.0, 0.0),
                check: None,
                mapping: None,
                physical_keys: false,
                session: Session::new(&data),
                profiles: Vec::new(),
                active: None,
                draft: None,
                apply_live: true,
                outbox: Outbox::default(),
                gate: FrameGate::default(),
                down: BTreeSet::new(),
                screen: Screen::Lighting,
                window_visible: true,
                preview_on: false,
                labels_of: None,
                labels: BTreeMap::new(),
                profile: None,
                profile_seen: None,
                preview_paused: false,
                shell: shell::ShellState::default(),
                card_menu: card_menu::CardMenuState::default(),
                lighting: lighting::LightingState::default(),
                customise: customise::CustomiseState::default(),
                keys: keys::KeysState::default(),
                layers: layers::LayersState::default(),
                paint: paint::PaintState::default(),
                effects: effects::PickerState::default(),
                looks: looks::LooksState::default(),
                share: share::ShareState::default(),
                presets: presets::PresetsState::default(),
                keyboard: devices::KeyboardState::default(),
                settings: Settings::default(),
            }),
            sdk: RefCell::new(None),
            update: RefCell::new(None),
            switches: RefCell::new(None),
            online: RefCell::new(None),
            preset_models: presets::Models::default(),
            preview_timer: Timer::default(),
            draft_timer: Timer::default(),
            settings_timer: Timer::default(),
            stage: RefCell::default(),
            covers: RefCell::default(),
            motion_timer: Timer::default(),
            clock: Cell::default(),
            last_tick: Cell::default(),
            ticks: Cell::default(),
        });
        app.refresh_reduced_motion();
        crate::roles::wire_art(window);
        app.wire_shell(window);
        app.wire_card_menu(window);
        // The layer list's menu shows presets: they are read first.
        area::ALL.iter().rev().for_each(|a| a.wire(&app, window));
        app.show_no_keyboard();
        app.sync_picker_color();
        app.settings_changed();
        app.send(Request::Subscribe(Topic::Devices), Tag::Subscribe);
        app.send(Request::ListDevices, Tag::ListDevices);
        app.send(Request::GetSettings, Tag::GetSettings);
        app.run_session(Session::connected);
        app.refresh_stage();
        app
    }

    pub(crate) fn send(&self, request: Request, tag: Tag) {
        (self.send)(request, tag);
    }

    /// One message from the daemon, on the UI thread.
    pub fn handle(&self, incoming: Incoming<Tag>) {
        match incoming {
            Incoming::Reply(tag, response) => self.on_reply(tag, response),
            Incoming::Event(Event::DeviceChanged(entry)) => self.device_changed(entry),
            Incoming::Event(Event::DeviceRemoved(id)) => self.device_removed(&id),
            Incoming::Event(Event::Preview {
                device,
                frame,
                keys_down,
            }) => self.preview_arrived(&device, frame, keys_down),
            Incoming::Event(Event::Labels {
                device,
                labels,
                profile,
            }) => self.labels_arrived(&device, labels, profile),
            Incoming::Event(event @ (Event::ProfilesChanged | Event::ActiveProfile(_))) => {
                self.with_session(|s| s.event(&event))
            }
            Incoming::Event(Event::ProviderChanged { provider }) => {
                log::info!("vendor SDK {provider} changed");
                self.sdk_provider_changed();
            }
            // The tray's "install support" prompt, clicked while this window is open.
            Incoming::Event(Event::OpenInstall { provider }) => self.open_install(&provider),
            Incoming::Event(Event::Light(on)) => self.light_switched(on),
            Incoming::Closed(why) => {
                log::info!("daemon closed the pipe ({why}), closing the window");
                self.flush_drafts();
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn on_reply(&self, tag: Tag, response: Response) {
        if tag.is_user_action() && !matches!(response, Response::Error(_) | Response::Applied(_)) {
            self.dismiss_error();
        }
        match (tag, response) {
            (Tag::Ask(screen, id), response) => {
                let answer = match response {
                    Response::Error(message) => Err(message),
                    response => Ok(response),
                };
                area::of(screen).replied(self, id, answer);
            }
            // The session tells its own failures.
            (Tag::Look(tag), response) => {
                if session::changes_the_light(&tag) {
                    self.state.borrow_mut().gate.answered();
                }
                self.with_session(|s| s.reply(tag, response));
            }
            // The picture does without them: nothing to tell the user.
            (Tag::Labels, Response::Error(message)) => log::warn!("no key labels: {message}"),
            (Tag::Labels, Response::Ok) => {}
            // Every answer is counted, a refusal too.
            (Tag::SetSwitch(device), response) => self.switch_replied(&device, response),
            (tag, Response::Error(message)) => self.on_error(tag, &message),
            (Tag::Subscribe | Tag::Unsubscribe | Tag::CheckCancel, Response::Ok) => {}
            (Tag::ListDevices, Response::Devices(list)) => self.devices_listed(list),
            (Tag::Layout(device), Response::Layout(layout)) => self.layout_arrived(&device, layout),
            (Tag::Frame(device, paint_gen), Response::Frame(frame)) => {
                self.frame_arrived(&device, paint_gen, frame)
            }
            (Tag::Pick(device, key), Response::Frame(frame)) => {
                self.pick_arrived(&device, key, &frame)
            }
            (Tag::SetOverride(_), Response::Ok) => {}
            (Tag::SetOverride(device), Response::Applied(message)) => {
                log::warn!("layout of {device} changed, but {message}");
                self.show_error(&format!("The layout changed, but {message}"));
            }
            (Tag::SwitchLayout(d), Response::Layout(layout)) => {
                self.switch_layout_arrived(&d, layout)
            }
            (Tag::CalLayout(d), Response::Layout(layout)) => self.cal_layout_arrived(&d, layout),
            (Tag::CalShow(_) | Tag::CalEnd(_), Response::Ok) => {}
            (Tag::CheckStart(d) | Tag::CheckAnswer(d), Response::LayoutCheck(state)) => {
                self.check_state(&d, state);
            }
            (Tag::CheckLayout(d, id), Response::Layout(layout)) => {
                self.check_layout(&d, &id, layout)
            }
            (Tag::Duplicate | Tag::Import, Response::Profile(profile)) => {
                self.look_added(profile.id, &profile.name)
            }
            (Tag::AddPreset, Response::Profile(profile)) => self.preset_added(profile),
            (Tag::GetSettings, Response::Settings(settings)) => {
                self.settings_loaded(settings);
                self.sdk_check_due();
                self.update_look_due();
            }
            (Tag::Sdk(job, step), Response::Ok) => self.sdk_daemon_replied(job, step, Ok(())),
            (Tag::SetSettings | Tag::SetLight, Response::Ok) => {}
            (Tag::SetLight, Response::Applied(message)) => {
                log::warn!("the light is switched, but {message}");
                self.show_error(&format!("The light is switched, but {message}"));
            }
            (tag, other) => log::warn!("unexpected reply to {tag:?}: {other:?}"),
        }
    }

    /// A request failed: say so calmly, and undo what the GUI assumed.
    fn on_error(&self, tag: Tag, message: &str) {
        log::warn!("daemon refused {tag:?}: {message}");
        // The SDK dialog tells its own failures.
        if let Tag::Sdk(job, step) = tag {
            self.sdk_daemon_replied(job, step, Err(message.to_owned()));
            return;
        }
        // The calibration dialog tells its own failures; one on its way out is not worth the user's attention.
        match tag {
            Tag::CalLayout(d) => return self.cal_layout_refused(&d, message),
            Tag::CalShow(d) => return self.cal_show_refused(&d, message),
            Tag::CalEnd(_) => return,
            _ => {}
        }
        // Cancelling a check the daemon already ended is not worth the user's attention.
        if tag != Tag::CheckCancel {
            self.show_error(&format!("Couldn't {}: {message}", tag.describe()));
        }
        match tag {
            Tag::CheckStart(_) | Tag::CheckAnswer(_) => self.close_check(false),
            // Only the GUI's own request failed: the daemon's check still runs.
            Tag::CheckLayout(..) => self.close_check(true),
            // The keyboard may not show what we drew, and the settings may not be what the screen says.
            Tag::SetSettings => self.send(Request::GetSettings, Tag::GetSettings),
            _ => {}
        }
    }

    /// The window reports physical keys (winit): the text fallback of the layout check goes quiet.
    pub fn use_physical_keys(&self) {
        self.state.borrow_mut().physical_keys = true;
    }
}
