//! The UI-thread controller: owns the daemon's view of the world (devices, the layout and frame of the
//! selected keyboard, the selection, the open dialogs), turns daemon messages into Slint models and Slint
//! callbacks into requests.
//!
//! Everything here runs on the UI thread. Requests go out through `SendFn` (the client's writer thread, see
//! `client.rs`) and replies and events come back through [`App::handle`] via `invoke_from_event_loop`, so no
//! call here ever waits on the daemon. The screens live in `ui/`; the files of this module hold one screen's
//! behaviour each: `lighting`, `devices` (list, switcher, layout list), `check` (layout check).

use std::{cell::RefCell, rc::Rc, time::Duration};

use led_core::{
    DeviceId, Frame, KeyId, Layout,
    device::{DeviceEntry, Event},
    ipc::{Request, Response},
};
use slint::{ComponentHandle, Model as _, ModelRc, SharedString, Timer, VecModel};

use crate::{
    KeyCap, MainWindow, Model,
    client::Incoming,
    paint::PaintBatcher,
    picker::{Hsv, Recents},
    selection::Selection,
};

mod check;
mod devices;
mod lighting;

/// One brush stroke tick: a drag sends at most one `SetKeyColors` per tick (about one display frame).
const PAINT_TICK: Duration = Duration::from_millis(16);

/// What a request was for, so its reply can be interpreted. The client hands it back with the reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tag {
    Subscribe,
    ListDevices,
    /// The layout in use of the device.
    Layout(DeviceId),
    /// `GetFrame`, with the paint count when it was sent (`State::paint_gen`).
    Frame(DeviceId, u64),
    /// `SetKeyColors` or `SetStaticColor`.
    Paint(DeviceId),
    SetOverride(DeviceId),
    CheckStart(DeviceId),
    CheckAnswer(DeviceId),
    /// A layout the check draws: `(device, layout id)`.
    CheckLayout(DeviceId, String),
    CheckCancel,
}

impl Tag {
    /// For the inline error: "Couldn't {this}: {the daemon's words}".
    fn describe(&self) -> &'static str {
        match self {
            Tag::Subscribe => "watch for keyboard changes",
            Tag::ListDevices => "list the keyboards",
            Tag::Layout(_) | Tag::CheckLayout(..) => "load the keyboard layout",
            Tag::Frame(..) => "read the key colors",
            Tag::Paint(_) => "apply the color",
            Tag::SetOverride(_) => "change the layout",
            Tag::CheckStart(_) | Tag::CheckAnswer(_) | Tag::CheckCancel => "run the layout check",
        }
    }
}

/// Queues a request for the daemon; never blocks.
pub type SendFn = Rc<dyn Fn(Request, Tag)>;

pub(crate) struct State {
    pub devices: Vec<DeviceEntry>,
    pub selected: Option<DeviceId>,
    /// Layout and colors of the selected device. The frame is what the GUI believes the keyboard shows: it
    /// is updated at once on every paint and corrected by `GetFrame` and by errors.
    pub layout: Option<Layout>,
    pub frame: Option<Frame>,
    /// Bumped by every local paint; a `GetFrame` answer from before it is stale and dropped.
    pub paint_gen: u64,
    pub selection: Selection,
    pub batcher: PaintBatcher,
    pub recents: Recents,
    pub hsv: Hsv,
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
    /// True once the winit hook reports physical keys; the text fallback then stays quiet.
    pub physical_keys: bool,
}

pub struct App {
    pub(crate) me: std::rc::Weak<App>,
    pub(crate) window: slint::Weak<MainWindow>,
    pub(crate) send: SendFn,
    pub(crate) state: RefCell<State>,
    pub(crate) keys: Rc<VecModel<KeyCap>>,
    pub(crate) check_keys: Rc<VecModel<KeyCap>>,
    pub(crate) devices_model: Rc<VecModel<crate::DeviceRow>>,
    pub(crate) picker_model: Rc<VecModel<crate::LayoutOption>>,
    pub(crate) recents_model: Rc<VecModel<slint::Color>>,
    pub(crate) paint_timer: Timer,
}

impl App {
    /// Builds the controller for `window`, wires every callback of the `Model` global and asks the daemon for
    /// the keyboards.
    pub fn new(window: &MainWindow, send: SendFn) -> Rc<App> {
        let app = Rc::new_cyclic(|me| App {
            me: me.clone(),
            window: window.as_weak(),
            send,
            state: RefCell::new(State {
                devices: Vec::new(),
                selected: None,
                layout: None,
                frame: None,
                paint_gen: 0,
                selection: Selection::default(),
                batcher: PaintBatcher::default(),
                recents: Recents::default(),
                hsv: Hsv {
                    h: 0.0,
                    s: 0.0,
                    v: 1.0,
                },
                unrecorded: None,
                stroke: None,
                pointer: (0.0, 0.0),
                hover: None,
                cursor: None,
                picker_device: None,
                check: None,
                physical_keys: false,
            }),
            keys: Rc::new(VecModel::default()),
            check_keys: Rc::new(VecModel::default()),
            devices_model: Rc::new(VecModel::default()),
            picker_model: Rc::new(VecModel::default()),
            recents_model: Rc::new(VecModel::default()),
            paint_timer: Timer::default(),
        });
        let model = window.global::<Model>();
        model.set_keys(ModelRc::from(app.keys.clone()));
        model.set_check_keys(ModelRc::from(app.check_keys.clone()));
        model.set_devices(ModelRc::from(app.devices_model.clone()));
        model.set_picker_options(ModelRc::from(app.picker_model.clone()));
        model.set_recents(ModelRc::from(app.recents_model.clone()));
        app.wire(&model);
        app.show_no_keyboard();
        app.sync_picker_color();
        app.send(
            Request::Subscribe(led_core::device::Topic::Devices),
            Tag::Subscribe,
        );
        app.send(Request::ListDevices, Tag::ListDevices);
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
            // M2: handled by the GUI session. The GUI subscribes to `Devices` only, so none arrive yet.
            Incoming::Event(
                Event::Preview { .. } | Event::ProfilesChanged | Event::ActiveProfile(_),
            ) => {}
            Incoming::Closed(why) => {
                log::info!("daemon closed the pipe ({why}), closing the window");
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn on_reply(&self, tag: Tag, response: Response) {
        match (tag, response) {
            (tag, Response::Error(message)) => self.on_error(tag, &message),
            (Tag::Subscribe | Tag::CheckCancel, Response::Ok) => {}
            (Tag::ListDevices, Response::Devices(list)) => self.devices_listed(list),
            (Tag::Layout(device), Response::Layout(layout)) => self.layout_arrived(&device, layout),
            (Tag::Frame(device, paint_gen), Response::Frame(frame)) => {
                self.frame_arrived(&device, paint_gen, frame)
            }
            (Tag::Paint(_) | Tag::SetOverride(_), Response::Ok) => {}
            (Tag::CheckStart(d) | Tag::CheckAnswer(d), Response::LayoutCheck(state)) => {
                self.check_state(&d, state);
            }
            (Tag::CheckLayout(d, id), Response::Layout(layout)) => {
                self.check_layout(&d, &id, layout)
            }
            (tag, other) => log::warn!("unexpected reply to {tag:?}: {other:?}"),
        }
    }

    /// A request failed: say so calmly, and undo what the GUI assumed.
    fn on_error(&self, tag: Tag, message: &str) {
        log::warn!("daemon refused {tag:?}: {message}");
        // Cancelling a check the daemon already ended is not worth the user's attention.
        if tag != Tag::CheckCancel {
            self.show_error(&format!("Couldn't {}: {message}", tag.describe()));
        }
        match tag {
            // The keyboard may not show what we drew: ask what it really shows.
            Tag::Paint(device) => self.request_frame(&device),
            Tag::CheckStart(_) | Tag::CheckAnswer(_) | Tag::CheckLayout(..) => {
                self.close_check(false)
            }
            _ => {}
        }
    }

    pub(crate) fn show_error(&self, text: &str) {
        self.with_model(|m| m.set_error(SharedString::from(text)));
    }

    pub(crate) fn dismiss_error(&self) {
        self.with_model(|m| m.set_error(SharedString::new()));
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
        on!(on_dismiss_error, |a| a.dismiss_error());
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
