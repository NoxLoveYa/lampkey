//! The UI-thread controller: owns the daemon's view of the world (devices, the layout and frame of the
//! selected keyboard, the profiles and the draft of the active one, the settings, the selection, the open
//! dialogs), turns daemon messages into Slint models and Slint callbacks into requests.
//!
//! Everything here runs on the UI thread. Requests go out through `SendFn` (the client's writer thread, see
//! `client.rs`) and replies and events come back through [`App::handle`] via `invoke_from_event_loop`, so no
//! call here ever waits on the daemon. The screens live in `ui/`; the files of this module hold one screen's
//! behaviour each: `lighting` (canvas, picker), `layers` (layer list, inspector, draft edits), `preview` (live
//! preview and Apply live), `profiles` (switcher, Profiles screen, prompts), `settings`, `devices` (list,
//! switcher, layout list), `check` (layout check).

use std::{
    cell::RefCell,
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
    switches::SwitchSetting,
};
use slint::{ComponentHandle, Model as _, ModelRc, SharedString, Timer, VecModel};

use crate::{
    KeyCap, MainWindow, Model, Screen,
    client::Incoming,
    draft::Draft,
    host::Host,
    picker::{Hsv, Recents},
    preview::{FrameGate, Outbox},
    selection::Selection,
    stack,
};

mod anim;
mod calibrate;
mod check;
mod devices;
mod layer_presets;
mod layers;
mod lighting;
mod mapping;
pub use mapping::{Fitted, MapRequest, Target as MapTarget};
mod online;
mod presets;
mod preview;
mod profiles;
mod sdk;
mod settings;
mod switches;

/// Edits of the draft coalesce into one `PreviewProfile` per tick (about one display frame).
const PREVIEW_TICK: Duration = Duration::from_millis(16);
/// A slider of Settings sends its value once it has rested this long.
const SETTINGS_TICK: Duration = Duration::from_millis(150);
/// How long "“Work” is active" stays on screen.
const SNACK_TIME: Duration = Duration::from_millis(2600);
/// A snack with a button, such as the Undo after saving a calibration.
const SNACK_ACTION_TIME: Duration = Duration::from_secs(8);
/// How long an inline error stays when nothing else clears it. It has no Dismiss button.
const ERROR_TIME: Duration = Duration::from_secs(8);

/// What the button on the snack does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SnackAction {
    /// "Undo" after a calibration was saved: the board gets its setting from before the save back.
    UndoSwitch {
        device: DeviceId,
        before: Option<SwitchSetting>,
    },
    /// "Use now" after a profile preset was added.
    UseProfile(ProfileId),
    /// "Undo" after a layer preset was applied: layer `index` of profile `profile` gets `before` back while it is
    /// still `after`. Ends with the next edit of the draft, a save, a revert or another profile's draft.
    UndoLayer {
        profile: ProfileId,
        index: usize,
        before: Box<led_core::Layer>,
        after: Box<led_core::Layer>,
    },
    /// "Undo" after a preset of Yours was deleted from the Preset menu: it is saved again.
    UndoDeletePreset(Box<led_core::preset::Preset>),
}

impl SnackAction {
    fn label(&self) -> &'static str {
        match self {
            SnackAction::UndoSwitch { .. }
            | SnackAction::UndoLayer { .. }
            | SnackAction::UndoDeletePreset(_) => "Undo",
            SnackAction::UseProfile(_) => "Use now",
        }
    }
}

/// What a request was for, so its reply can be interpreted. The client hands it back with the reply.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    pub recents: Recents,
    pub hsv: Hsv,
    /// The swatch of the selected layer's color list that the picker edits.
    pub color_index: usize,
    /// A color applied to the selection but not yet recorded in the recents.
    pub unrecorded: Option<led_core::Rgb>,
    /// Where the brush was last seen during a drag.
    pub stroke: Option<(f32, f32)>,
    pub pointer: (f32, f32),
    pub hover: Option<KeyId>,
    /// The keyboard cursor of the canvas.
    pub cursor: Option<KeyId>,
    pub picker_device: Option<DeviceId>,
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
    /// The add-layer tile under the pointer or the keyboard, and the pictures playing for it.
    pub hovered_tile: Option<usize>,
    pub anim: anim::Anim,
    pub presets: presets::PresetsState,

    // The Profiles screen.
    pub selected_profile: Option<ProfileId>,
    /// The saved profile of `selected_profile` when it is not the active one.
    pub detail: Option<Profile>,
    /// A profile to switch to once the unsaved-changes prompt is answered, or to delete once confirmed.
    pub pending_profile: Option<ProfileId>,
    /// "Edit lighting" on another profile: go to Lighting once it is active.
    pub edit_after_switch: bool,
    /// The profile to activate once Save (of the unsaved-changes prompt) is answered.
    pub switch_after_save: Option<ProfileId>,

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
    pub(crate) snack_timer: Timer,
    /// What the button of the snack on screen does; gone when the snack is replaced or its timer fires.
    snack_action: RefCell<Option<SnackAction>>,
    pub(crate) error_timer: Timer,
    pub(crate) anim_timer: Timer,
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

impl App {
    /// Builds the controller for `window`, wires every callback of the `Model` global and asks the daemon for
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
                recents: Recents::default(),
                hsv: Hsv {
                    h: 0.0,
                    s: 0.0,
                    v: 1.0,
                },
                color_index: 0,
                unrecorded: None,
                stroke: None,
                pointer: (0.0, 0.0),
                hover: None,
                cursor: None,
                picker_device: None,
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
                hovered_tile: None,
                anim: anim::Anim::default(),
                presets: presets::PresetsState::default(),
                selected_profile: None,
                detail: None,
                pending_profile: None,
                edit_after_switch: false,
                switch_after_save: None,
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
            snack_timer: Timer::default(),
            snack_action: RefCell::new(None),
            error_timer: Timer::default(),
            anim_timer: Timer::default(),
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
        model.set_reduced_motion(app.host.reduced_motion());
        app.wire(&model);
        app.wire_mapping();
        app.presets_init();
        app.layer_presets_init();
        app.show_no_keyboard();
        app.sync_picker_color();
        app.sync_settings_ui();
        app.send(Request::Subscribe(Topic::Devices), Tag::Subscribe);
        app.send(Request::Subscribe(Topic::Profiles), Tag::Subscribe);
        app.send(Request::ListDevices, Tag::ListDevices);
        app.send(Request::ListProfiles, Tag::ListProfiles);
        app.send(Request::GetSettings, Tag::GetSettings);
        app.update_preview_subscription();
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
                s.switch_after_save = None;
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

    /// The inline error has no Dismiss: it goes after a while, or with the next action that works.
    pub(crate) fn show_error(&self, text: &str) {
        self.with_model(|m| m.set_error(SharedString::from(text)));
        let weak = self.window.clone();
        self.error_timer
            .start(slint::TimerMode::SingleShot, ERROR_TIME, move || {
                if let Some(w) = weak.upgrade() {
                    w.global::<Model>().set_error(SharedString::new());
                }
            });
    }

    pub(crate) fn dismiss_error(&self) {
        self.error_timer.stop();
        self.with_model(|m| {
            if !m.get_error().is_empty() {
                m.set_error(SharedString::new());
            }
        });
    }

    /// A short confirmation at the bottom of the window.
    pub(crate) fn show_snack(&self, text: &str) {
        self.snack(text, None, SNACK_TIME);
    }

    /// A confirmation with a button ("Undo"); it stays longer, so there is time to read it and decide.
    pub(crate) fn show_snack_action(&self, text: &str, action: SnackAction) {
        self.snack(text, Some(action), SNACK_ACTION_TIME);
    }

    /// Replaces the snack and its action; both go when the timer fires.
    fn snack(&self, text: &str, action: Option<SnackAction>, time: Duration) {
        self.with_model(|m| {
            m.set_snack_text(SharedString::from(text));
            m.set_snack_action(SharedString::from(
                action.as_ref().map_or("", SnackAction::label),
            ));
            m.set_snack_open(true);
        });
        *self.snack_action.borrow_mut() = action;
        let weak = self.me.clone();
        self.snack_timer
            .start(slint::TimerMode::SingleShot, time, move || {
                if let Some(app) = weak.upgrade() {
                    app.snack_action.borrow_mut().take();
                    app.with_model(|m| m.set_snack_open(false));
                }
            });
    }

    /// The button on the snack. Only what the snack on screen offers: once it timed out or was replaced, nothing.
    pub(crate) fn snack_action_clicked(&self) {
        let Some(action) = self.snack_action.borrow_mut().take() else {
            return;
        };
        match action {
            SnackAction::UndoSwitch { device, before } => self.undo_switch(device, before),
            SnackAction::UseProfile(id) => {
                self.with_model(|m| m.set_snack_open(false));
                self.pick_profile_id(id);
            }
            SnackAction::UndoLayer {
                profile,
                index,
                before,
                after,
            } => self.undo_layer(&profile, index, *before, &after),
            SnackAction::UndoDeletePreset(preset) => {
                self.with_model(|m| m.set_snack_open(false));
                self.undo_delete_preset(&preset);
            }
        }
    }

    /// The draft changed: the toast that offers to undo a layer preset ends (`docs/LIGHTING.md` §4.2).
    pub(crate) fn drop_layer_undo(&self) {
        let is_undo = matches!(
            *self.snack_action.borrow(),
            Some(SnackAction::UndoLayer { .. })
        );
        if is_undo {
            self.snack_action.borrow_mut().take();
            self.snack_timer.stop();
            self.with_model(|m| m.set_snack_open(false));
        }
    }

    /// Rebuilds the recents row of the inspector.
    pub(crate) fn sync_recents(&self) {
        let colors: Vec<slint::Color> = self
            .state
            .borrow()
            .recents
            .as_slice()
            .iter()
            .map(|&c| lighting::to_color(c))
            .collect();
        self.recents_model.set_vec(colors);
    }

    fn wire(&self, model: &Model<'_>) {
        let rc = |app: &App| {
            app.me
                .upgrade()
                .expect("the app outlives its window callbacks")
        };
        let app = rc(self);
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = app.me.clone();
                model.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_canvas_down, |a, x, y, shift, ctrl| a
            .canvas_down((x, y), shift || ctrl));
        on!(on_canvas_move, |a, x, y, pressed| a
            .canvas_move((x, y), pressed));
        on!(on_canvas_up, |a, x, y| a.canvas_up((x, y)));
        on!(on_canvas_leave, |a| a.canvas_leave());
        on!(on_canvas_arrow, |a, dir| a.canvas_arrow(dir));
        on!(on_canvas_activate, |a| a.canvas_activate());
        on!(on_color_edited, |a| a.color_edited());
        on!(on_hex_edited, |a, text| a.hex_edited(&text));
        on!(on_swatch_clicked, |a, i| a.swatch_clicked(i as usize));
        on!(on_fill_all, |a| a.fill_all());
        on!(on_clear_paint, |a| a.clear_paint());
        on!(on_select_device, |a, id| a
            .select_device(&DeviceId(id.to_string())));
        on!(on_open_layout_picker, |a, id| a
            .open_layout_picker(&DeviceId(id.to_string())));
        on!(on_layout_picked, |a, id| a.layout_picked(&id));
        on!(on_start_check, |a, id| a
            .start_check(&DeviceId(id.to_string())));
        on!(on_check_skip, |a| a.check_skip());
        on!(on_check_cancel, |a| a.check_cancel());
        on!(on_check_confirm, |a| a.check_confirm());
        on!(on_check_choose_manually, |a| a.check_choose_manually());
        on!(on_check_key_text, |a, text| a.check_key_text(&text));
        on!(on_snack_action_clicked, |a| a.snack_action_clicked());
        on!(on_retry_device, |a, _id| a.retry_devices());
        on!(on_banner_clicked, |a| a.banner_clicked());
        on!(on_toggle_preview, |a| a.toggle_preview());
        on!(on_arm_pick, |a| a.arm_pick());
        on!(on_cancel_pick, |a| a.cancel_pick());
        on!(on_paint_keys, |a| a.show_paint_layer());
        on!(on_clear_selection, |a| a.clear_selection());

        // Draft header and layers.
        on!(on_set_apply_live, |a, on| a.set_apply_live(on));
        on!(on_save_profile, |a| a.save_profile());
        on!(on_revert_profile, |a| a.revert_profile());
        on!(on_pick_profile, |a, id| a.pick_profile(&id));
        on!(on_manage_profiles, |a| a.manage_profiles());
        on!(on_select_layer, |a, i| a.select_layer(i as usize));
        on!(on_toggle_layer, |a, i| a.toggle_layer(i as usize));
        on!(on_move_layer, |a, i, up| a.move_layer(i as usize, up));
        on!(on_delete_layer, |a, i| a.delete_layer(i as usize));
        on!(on_move_layer_to, |a, from, to| a
            .move_layer_to(from as usize, to as usize));
        on!(on_add_layer, |a, kind| a.add_layer(kind));
        on!(on_rename_layer, |a, i, name| a
            .rename_layer(i as usize, &name));
        on!(on_gallery_hover, |a, i, over| a.gallery_hover(i, over));
        on!(on_pd_thumb_resized, |a| a.sync_profiles_ui());
        on!(on_gallery_changed, |a| a.gallery_changed());
        model.on_drop_index(|from, dy, pitch, len| {
            stack::drop_index(from.max(0) as usize, dy, pitch, len.max(0) as usize) as i32
        });
        model.on_row_shift(|row, from, target| {
            stack::make_room(
                row.max(0) as usize,
                from.max(0) as usize,
                target.max(0) as usize,
            )
        });
        on!(on_set_speed, |a, v| a.set_speed(v));
        on!(on_set_direction, |a, i| a.set_direction(i as usize));
        on!(on_select_color, |a, i| a.select_color(i as usize));
        on!(on_add_color, |a| a.add_color());
        on!(on_remove_color, |a, i| a.remove_color(i as usize));
        on!(on_move_color, |a, from, to| a
            .move_color(from as usize, to as usize));
        on!(on_set_layer_brightness, |a, v| a.set_layer_brightness(v));
        on!(on_set_layer_opacity, |a, v| a.set_layer_opacity(v));

        // Prompts.
        on!(on_prompt_primary_clicked, |a| a.prompt_primary());
        on!(on_prompt_secondary_clicked, |a| a.prompt_secondary());
        on!(on_prompt_cancelled, |a| a.prompt_cancelled());

        // The Profiles screen.
        on!(on_select_profile, |a, id| a.select_profile(&id));
        on!(on_new_profile, |a| a.new_profile());
        on!(on_duplicate_profile, |a| a.duplicate_profile());
        on!(on_start_rename, |a| a.start_rename());
        on!(on_commit_rename, |a, text| a.commit_rename(&text));
        on!(on_cancel_rename, |a| a.cancel_rename());
        on!(on_delete_profile, |a| a.ask_delete_profile());
        on!(on_import_profile, |a| a.import_profile());
        on!(on_export_profile, |a| a.export_profile());
        on!(on_activate_profile, |a| a.activate_selected());
        on!(on_edit_lighting, |a| a.edit_lighting());

        // Settings.
        on!(on_login_toggled, |a, on| a.login_toggled(on));
        on!(on_exit_picked, |a, i| a.exit_picked(i as usize));
        on!(on_brightness_edited, |a, v| a.brightness_edited(v));
        on!(on_fps_picked, |a, i| a.fps_picked(i as usize));
        on!(on_pause_toggled, |a, on| a.pause_toggled(on));
        on!(on_updates_toggled, |a, on| a.updates_toggled(on));
        on!(on_log_picked, |a, i| a.log_picked(i as usize));
        on!(on_theme_picked, |a, dark| a.theme_picked(dark));
        on!(on_open_data_folder, |a| a.open_data_folder());
        on!(on_reset_settings, |a| a.ask_reset_settings());

        // What the window shows.
        on!(on_screen_changed, |a, screen| a.screen_changed(screen));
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
