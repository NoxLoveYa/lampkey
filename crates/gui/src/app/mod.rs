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
    collections::{BTreeSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use led_core::{
    DeviceId, Frame, KeyId, Layout, Profile, ProfileId, Settings,
    device::{DeviceEntry, Event, Topic},
    ipc::{Request, Response},
    profile::ProfileSummary,
};
use slint::{ComponentHandle, Model as _, ModelRc, Timer, VecModel};

use crate::{
    KeyCap, MainWindow, Model, Screen,
    client::Incoming,
    draft::Draft,
    host::Host,
    preview::{FrameGate, Outbox},
    selection::Selection,
};

mod anim;
mod area;
mod calibrate;
mod canvas;
mod check;
mod covers;
mod customise;
mod devices;
mod edit;
mod effects;
mod keys;
mod layer_presets;
mod layers;
mod lighting;
mod looks;
mod mapping;
pub use mapping::{Fitted, MapRequest, Target as MapTarget};
mod motion;
mod online;
mod paint;
mod presets;
mod preview;
mod sdk;
mod settings;
mod shell;
mod stage;
mod switches;
#[cfg(test)]
mod tests;

/// Edits of the draft coalesce into one `PreviewProfile` per tick (about one display frame).
const PREVIEW_TICK: Duration = Duration::from_millis(16);
/// A slider of Settings sends its value once it has rested this long.
const SETTINGS_TICK: Duration = Duration::from_millis(150);
/// What a request was for, so its reply can be interpreted. The client hands it back with the reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Tag {
    Subscribe,
    Unsubscribe,
    ListDevices,
    /// The layout in use of the device.
    Layout(DeviceId),
    /// `GetFrame`, with the paint count when it was sent (`State::paint_gen`).
    Frame(DeviceId, u64),
    SetOverride(DeviceId),
    CheckStart(DeviceId),
    CheckAnswer(DeviceId),
    /// A layout the check draws: `(device, layout id)`.
    CheckLayout(DeviceId, String),
    CheckCancel,
    ListProfiles,
    /// The saved active profile, to start a draft from.
    Draft(ProfileId),
    /// A profile the Profiles screen shows.
    Detail(ProfileId),
    Preview,
    Save,
    Revert,
    SetActive(ProfileId),
    Create,
    Duplicate,
    Import,
    /// The plain profile of a profile preset.
    AddPreset,
    Export(PathBuf),
    Rename(ProfileId, String),
    Delete(ProfileId),
    GetSettings,
    SetSettings,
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
            Tag::ListDevices => "list the keyboards",
            Tag::Layout(_) | Tag::CheckLayout(..) | Tag::SwitchLayout(_) | Tag::CalLayout(_) => {
                "load the keyboard layout"
            }
            Tag::CalShow(_) | Tag::CalEnd(_) => "calibrate the switch colour",
            Tag::SetSwitch(_) => "change the switch correction",
            Tag::Frame(..) => "read the key colors",
            Tag::SetOverride(_) => "change the layout",
            Tag::CheckStart(_) | Tag::CheckAnswer(_) | Tag::CheckCancel => "run the layout check",
            Tag::ListProfiles => "list the profiles",
            Tag::Draft(_) | Tag::Detail(_) => "load the profile",
            Tag::Preview => "apply the change",
            Tag::Save => "save the profile",
            Tag::Revert => "revert the profile",
            Tag::SetActive(_) => "switch profile",
            Tag::Create => "create the profile",
            Tag::Duplicate => "duplicate the profile",
            Tag::Import => "import the profile",
            Tag::AddPreset => "add the preset",
            Tag::Export(_) => "export the profile",
            Tag::Rename(..) => "rename the profile",
            Tag::Delete(_) => "delete the profile",
            Tag::GetSettings => "read the settings",
            Tag::SetSettings => "save the settings",
            Tag::Sdk(..) => "change the lighting SDK",
            Tag::Ask(..) => "do that",
        }
    }

    /// A request the user's own action made (not the GUI's reads): its success clears an old error.
    fn is_user_action(&self) -> bool {
        matches!(
            self,
            Tag::Preview
                | Tag::Save
                | Tag::Revert
                | Tag::SetActive(_)
                | Tag::Create
                | Tag::Duplicate
                | Tag::Import
                | Tag::AddPreset
                | Tag::Export(_)
                | Tag::Rename(..)
                | Tag::Delete(_)
                | Tag::SetSettings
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
    /// Layout and colors of the selected device. The frame is what the canvas shows: the daemon's preview frames
    /// while Lighting is open, corrected at once by the brush.
    pub layout: Option<Layout>,
    pub frame: Option<Frame>,
    /// Bumped by every local edit; a `GetFrame` answer from before it is stale and dropped.
    pub paint_gen: u64,
    pub selection: Selection,
    pub pointer: (f32, f32),
    pub hover: Option<KeyId>,
    /// The keyboard cursor of the canvas.
    pub cursor: Option<KeyId>,
    pub check: Option<check::Check>,
    /// The key mapping window while it is open.
    pub mapping: Option<mapping::Session>,
    /// True once the winit hook reports physical keys; the text fallback then stays quiet.
    pub physical_keys: bool,

    // Profiles and the draft.
    pub profiles: Vec<ProfileSummary>,
    pub active: Option<ProfileId>,
    /// The editable copy of the active profile; `None` until it is loaded.
    pub draft: Option<Draft>,
    /// The profile whose `GetProfile` for the draft is in flight.
    pub draft_loading: Option<ProfileId>,
    pub apply_live: bool,
    /// Copies of the profiles sent with `SaveProfile`, oldest first: a reply `Ok` saved the first.
    pub saving: VecDeque<Profile>,
    pub outbox: Outbox,
    pub gate: FrameGate,
    /// Keys physically down (from `Event::Preview`).
    pub down: BTreeSet<KeyId>,
    pub screen: Screen,
    pub window_visible: bool,
    pub preview_on: bool,
    /// The canvas is frozen: the daemon's preview frames are ignored (the keyboard keeps its lighting).
    pub preview_paused: bool,
    pub anim: anim::Anim,
    pub shell: shell::ShellState,

    // What one area alone remembers.
    #[allow(dead_code, reason = "for the screen part")]
    pub lighting: lighting::LightingState,
    #[allow(dead_code, reason = "for the screen part")]
    pub customise: customise::CustomiseState,
    #[allow(dead_code, reason = "for the screen part")]
    pub keys: keys::KeysState,
    #[allow(dead_code, reason = "for the screen part")]
    pub layers: layers::LayersState,
    #[allow(dead_code, reason = "for the screen part")]
    pub settings_area: settings::SettingsState,
    pub paint: paint::PaintState,
    pub effects: effects::PickerState,
    pub looks: looks::LooksState,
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
    /// The vendor SDK flow; `None` until `enable_sdk`.
    pub(crate) sdk: RefCell<Option<sdk::SdkCtl>>,
    /// The switch picker and per-key dialog; `None` until `enable_switches`.
    pub(crate) switches: RefCell<Option<switches::SwitchCtl>>,
    /// The online presets' workers; `None` until `enable_online`.
    pub(crate) online: RefCell<Option<online::Ctl>>,
    pub(crate) keys: Rc<VecModel<KeyCap>>,
    pub(crate) check_keys: Rc<VecModel<KeyCap>>,
    pub(crate) devices_model: Rc<VecModel<crate::DeviceRow>>,
    pub(crate) picker_model: Rc<VecModel<crate::LayoutOption>>,
    pub(crate) recents_model: Rc<VecModel<slint::Color>>,
    pub(crate) layers_model: Rc<VecModel<crate::LayerRow>>,
    pub(crate) insp_colors_model: Rc<VecModel<slint::Color>>,
    pub(crate) swatches_model: Rc<VecModel<slint::Color>>,
    pub(crate) strip_model: Rc<VecModel<crate::StripStop>>,
    pub(crate) profiles_model: Rc<VecModel<crate::ProfileRow>>,
    pub(crate) preset_models: presets::Models,
    pub(crate) preview_timer: Timer,
    pub(crate) settings_timer: Timer,
    pub(crate) toast_timer: Timer,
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
    if model.row_count() != next.len() {
        model.set_vec(next);
        return;
    }
    for (i, row) in next.into_iter().enumerate() {
        if model.row_data(i).as_ref() != Some(&row) {
            model.set_row_data(i, row);
        }
    }
}

impl Screen {
    /// The screens from before v3 show several of the new ones in one: these are Lighting.
    pub(crate) fn shows_lighting(self) -> bool {
        use Screen::*;
        matches!(self, Lighting | Customise | Keys | Layers | Picker)
    }

    /// And these are Presets.
    pub(crate) fn shows_presets(self) -> bool {
        matches!(self, Screen::Presets | Screen::Preset | Screen::Match)
    }
}

impl App {
    /// Builds the controller for `window`, lets every area wire its callbacks and asks the daemon for
    /// the keyboards, the profiles and the settings.
    pub fn new(window: &MainWindow, send: SendFn, host: Rc<dyn Host>) -> Rc<App> {
        let app = Rc::new_cyclic(|me| App {
            me: me.clone(),
            window: window.as_weak(),
            send,
            host,
            state: RefCell::new(State {
                devices: Vec::new(),
                selected: None,
                layout: None,
                frame: None,
                paint_gen: 0,
                selection: Selection::default(),
                pointer: (0.0, 0.0),
                hover: None,
                cursor: None,
                check: None,
                mapping: None,
                physical_keys: false,
                profiles: Vec::new(),
                active: None,
                draft: None,
                draft_loading: None,
                apply_live: true,
                saving: VecDeque::new(),
                outbox: Outbox::default(),
                gate: FrameGate::default(),
                down: BTreeSet::new(),
                screen: Screen::Lighting,
                window_visible: true,
                preview_on: false,
                preview_paused: false,
                anim: anim::Anim::default(),
                shell: shell::ShellState::default(),
                lighting: lighting::LightingState::default(),
                customise: customise::CustomiseState::default(),
                keys: keys::KeysState::default(),
                layers: layers::LayersState::default(),
                settings_area: settings::SettingsState::default(),
                paint: paint::PaintState::default(),
                effects: effects::PickerState::default(),
                looks: looks::LooksState::default(),
                presets: presets::PresetsState::default(),
                keyboard: devices::KeyboardState::default(),
                settings: Settings::default(),
            }),
            sdk: RefCell::new(None),
            switches: RefCell::new(None),
            online: RefCell::new(None),
            keys: Rc::new(VecModel::default()),
            check_keys: Rc::new(VecModel::default()),
            devices_model: Rc::new(VecModel::default()),
            picker_model: Rc::new(VecModel::default()),
            recents_model: Rc::new(VecModel::default()),
            layers_model: Rc::new(VecModel::default()),
            insp_colors_model: Rc::new(VecModel::default()),
            swatches_model: Rc::new(VecModel::default()),
            strip_model: Rc::new(VecModel::default()),
            profiles_model: Rc::new(VecModel::default()),
            preset_models: presets::Models::default(),
            preview_timer: Timer::default(),
            settings_timer: Timer::default(),
            toast_timer: Timer::default(),
            stage: RefCell::default(),
            covers: RefCell::default(),
            motion_timer: Timer::default(),
            clock: Cell::default(),
            last_tick: Cell::default(),
            ticks: Cell::default(),
        });
        let model = window.global::<Model>();
        model.set_keys(ModelRc::from(app.keys.clone()));
        model.set_check_keys(ModelRc::from(app.check_keys.clone()));
        model.set_devices(ModelRc::from(app.devices_model.clone()));
        model.set_picker_options(ModelRc::from(app.picker_model.clone()));
        model.set_recents(ModelRc::from(app.recents_model.clone()));
        model.set_layers(ModelRc::from(app.layers_model.clone()));
        model.set_insp_colors(ModelRc::from(app.insp_colors_model.clone()));
        model.set_insp_swatches(ModelRc::from(app.swatches_model.clone()));
        model.set_insp_strip(ModelRc::from(app.strip_model.clone()));
        model.set_profiles(ModelRc::from(app.profiles_model.clone()));
        model.set_apply_live(true);
        app.refresh_reduced_motion();
        app.wire_shell(window);
        // The layer list's menu shows presets: they are read first.
        area::ALL.iter().rev().for_each(|a| a.wire(&app, window));
        app.show_no_keyboard();
        app.sync_picker_color();
        app.settings_changed();
        app.send(Request::Subscribe(Topic::Devices), Tag::Subscribe);
        app.send(Request::Subscribe(Topic::Profiles), Tag::Subscribe);
        app.send(Request::ListDevices, Tag::ListDevices);
        app.send(Request::ListProfiles, Tag::ListProfiles);
        app.send(Request::GetSettings, Tag::GetSettings);
        app.refresh_stage();
        app
    }

    pub(crate) fn send(&self, request: Request, tag: Tag) {
        (self.send)(request, tag);
    }

    /// Runs `f` with the `Model` global while the window lives.
    pub(crate) fn with_model<R>(&self, f: impl FnOnce(&Model<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let model = window.global::<Model>();
        Some(f(&model))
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
            Incoming::Event(Event::ProfilesChanged) => {
                self.send(Request::ListProfiles, Tag::ListProfiles)
            }
            Incoming::Event(Event::ActiveProfile(active)) => self.active_changed(active.id),
            Incoming::Event(Event::ProviderChanged { provider }) => {
                log::info!("vendor SDK {provider} changed");
                self.sdk_provider_changed();
            }
            // The tray's "install support" prompt, clicked while this window is open.
            Incoming::Event(Event::OpenInstall { provider }) => self.open_install(&provider),
            Incoming::Closed(why) => {
                log::info!("daemon closed the pipe ({why}), closing the window");
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn on_reply(&self, tag: Tag, response: Response) {
        if tag.is_user_action() && !matches!(response, Response::Error(_)) {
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
            (tag, Response::Error(message)) => self.on_error(tag, &message),
            (Tag::Subscribe | Tag::Unsubscribe | Tag::CheckCancel, Response::Ok) => {}
            (Tag::ListDevices, Response::Devices(list)) => self.devices_listed(list),
            (Tag::Layout(device), Response::Layout(layout)) => self.layout_arrived(&device, layout),
            (Tag::Frame(device, paint_gen), Response::Frame(frame)) => {
                self.frame_arrived(&device, paint_gen, frame)
            }
            (Tag::SetOverride(_) | Tag::SetSwitch(_), Response::Ok) => {}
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
            (Tag::ListProfiles, Response::Profiles(list)) => self.profiles_listed(list),
            (Tag::Draft(id), Response::Profile(profile)) => self.draft_loaded(&id, profile),
            (Tag::Detail(id), Response::Profile(profile)) => self.detail_loaded(&id, profile),
            (Tag::Preview, Response::Ok) => self.state.borrow_mut().gate.answered(),
            (Tag::Save, Response::Ok) => self.saved(),
            (Tag::Revert, Response::Profile(profile)) => self.reverted(profile),
            (Tag::SetActive(_), Response::Ok) => self.state.borrow_mut().gate.answered(),
            (Tag::Create, Response::Profile(profile)) => self.profile_added(profile, true),
            (Tag::Duplicate | Tag::Import, Response::Profile(profile)) => {
                self.profile_added(profile, false)
            }
            (Tag::AddPreset, Response::Profile(profile)) => self.preset_added(profile),
            (Tag::Export(path), Response::ProfileJson(json)) => self.exported(&path, &json),
            (Tag::Rename(id, name), Response::Ok) => self.renamed(&id, &name),
            (Tag::Delete(id), Response::Ok) => self.deleted(&id),
            (Tag::GetSettings, Response::Settings(settings)) => {
                self.settings_loaded(settings);
                self.sdk_check_due();
            }
            (Tag::Sdk(job, step), Response::Ok) => self.sdk_daemon_replied(job, step, Ok(())),
            (Tag::SetSettings, Response::Ok) => {}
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
        if let Tag::SetSwitch(_) = tag {
            self.switch_refused(message);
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
            Tag::CheckStart(_) | Tag::CheckAnswer(_) | Tag::CheckLayout(..) => {
                self.close_check(false)
            }
            Tag::Preview => self.state.borrow_mut().gate.answered(),
            Tag::Save => {
                let mut s = self.state.borrow_mut();
                s.saving.pop_front();
                s.looks.switch_after_save = None;
            }
            Tag::Revert | Tag::SetActive(_) => self.state.borrow_mut().gate.answered(),
            // The keyboard may not show what we drew, and the settings may not be what the screen says.
            Tag::SetSettings => self.send(Request::GetSettings, Tag::GetSettings),
            Tag::Draft(id) => {
                let mut s = self.state.borrow_mut();
                if s.draft_loading.as_ref() == Some(&id) {
                    s.draft_loading = None;
                }
            }
            Tag::Delete(_) | Tag::Rename(..) => self.send(Request::ListProfiles, Tag::ListProfiles),
            _ => {}
        }
    }

    /// Keeps `Model.tool` readable from tests and from the key handlers.
    pub(crate) fn tool(&self) -> crate::Tool {
        self.with_model(|m| m.get_tool())
            .unwrap_or(crate::Tool::Brush)
    }

    /// The window reports physical keys (winit): the text fallback of the layout check goes quiet.
    pub fn use_physical_keys(&self) {
        self.state.borrow_mut().physical_keys = true;
    }

    /// For tests: how many rows the device list shows.
    #[doc(hidden)]
    pub fn device_row_count(&self) -> usize {
        self.devices_model.row_count()
    }
}
