//! The keyboard screen with all it depends on: a daemon that answers, the switches and the drivers. The tests of the
//! setup and of the ways out use it.

use gui::{KeyboardUi, Sdk, Stage, SwitchSetup, Switches, app::Tag, client::Incoming};
use led_core::{
    DeviceId, KeyId, Layout, LayoutStatus,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, Event, LayoutCheckState},
    ipc::{Request, Response},
    provider::LayoutChoice,
    switches::SwitchSetting,
};
use slint::{ComponentHandle, Model as _};

use super::{
    drivers::{Drivers, WOOTING},
    rig::builtin_index,
};
use crate::support::{
    HEIGHT, WIDTH,
    daemon::{Ctx, entry},
    resize, set_dark, settle, shot,
};

macro_rules! board {
    ($name:literal) => {
        Layout::from_json(include_str!(concat!(
            "../../../../provider-wooting/layouts/wooting/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

pub fn he60_plus() -> Layout {
    board!("60he-plus-ansi")
}

pub fn he60_plus_iso() -> Layout {
    board!("60he-plus-iso")
}

pub fn he80() -> Layout {
    board!("80he-ansi")
}

pub fn two_he() -> Layout {
    board!("two-he-ansi")
}

fn choice(layout: &Layout) -> LayoutChoice {
    LayoutChoice {
        id: layout.id.clone(),
        name: layout.name.clone(),
        variant: layout.variant,
        verified: true,
    }
}

/// A keyboard in use, with the layouts `layouts`; the first one is on it.
pub fn keyboard(id: &str, name: &str, layouts: &[Layout]) -> DeviceEntry {
    DeviceEntry {
        layout: Some(DeviceLayout {
            id: layouts[0].id.clone(),
            status: LayoutStatus::Exact,
            verified: true,
            choices: layouts.iter().map(choice).collect(),
        }),
        ..entry(id, name, DeviceStatus::Ready, None)
    }
}

pub fn with_switch(mut entry: DeviceEntry, switch: SwitchSetting) -> DeviceEntry {
    entry.switch = Some(std::sync::Arc::new(switch));
    entry
}

pub fn lekker() -> SwitchSetting {
    SwitchSetting::new("wooting/lekker-l60", "Lekker L60", [1.0, 0.94, 0.9])
}

pub fn id(id: &str) -> DeviceId {
    DeviceId(id.into())
}

pub struct Desk {
    pub c: Ctx,
    /// Their folder lives as long as this.
    _drivers: Drivers,
}

impl Desk {
    /// `installed`: the version of the Wooting driver on this computer. The list has 1.8.0.
    pub fn new(installed: Option<&str>) -> Self {
        let installed: Vec<_> = installed.map(|v| (WOOTING, v)).into_iter().collect();
        Self::with(Drivers::new(&[WOOTING], &installed))
    }

    pub fn with((drivers, env): (Drivers, gui::sdk::Env)) -> Self {
        let c = Ctx::new();
        c.app.enable_switches(SwitchSetup {
            yours: c.files().join("switches"),
            cache: c.files().join("cache").join("index.json"),
            builtin: builtin_index(),
            online: None,
        });
        c.app.enable_sdk(env);
        Self {
            c,
            _drivers: drivers,
        }
    }

    /// Connects `devices`; the daemon answers with `layout` for each of them.
    pub fn plug(&self, layout: Layout, devices: Vec<DeviceEntry>) {
        {
            let mut fake = self.c.fake.borrow_mut();
            fake.layout = layout;
            fake.devices = devices.clone();
        }
        self.c.app.handle(Incoming::Reply(
            Tag::ListDevices,
            Response::Devices(devices),
        ));
        self.c.pump();
    }

    pub fn change(&self, entry: DeviceEntry) {
        self.c
            .app
            .handle(Incoming::Event(Event::DeviceChanged(entry)));
        self.c.pump();
    }

    pub fn ui(&self) -> KeyboardUi<'_> {
        self.c.window.global()
    }

    pub fn sw(&self) -> Switches<'_> {
        self.c.window.global()
    }

    pub fn sdk(&self) -> Sdk<'_> {
        self.c.window.global()
    }

    /// What was asked of the daemon since the last call besides what Lighting reads.
    pub fn asked(&self) -> Vec<Request> {
        self.c
            .take()
            .into_iter()
            .filter(|(_, tag)| {
                matches!(
                    tag,
                    Tag::CheckStart(_)
                        | Tag::CheckAnswer(_)
                        | Tag::CheckCancel
                        | Tag::SetOverride(_)
                        | Tag::SetSwitch(_)
                        | Tag::SwitchLayout(_)
                        | Tag::CalLayout(_)
                        | Tag::CalShow(_)
                        | Tag::CalEnd(_)
                        | Tag::TestStart(_)
                        | Tag::TestAnswer(_)
                        | Tag::TestEnd
                )
            })
            .map(|(request, _)| request)
            .collect()
    }

    /// The daemon lights `key` as step `step` of 3 on `layout`.
    pub fn check_step(&self, device: &str, step: u8, key: KeyId, layout: &Layout) {
        self.check_says(
            device,
            LayoutCheckState::Step {
                step,
                of: 3,
                key,
                layout_id: layout.id.clone(),
            },
        );
        self.c.app.handle(Incoming::Reply(
            Tag::CheckLayout(id(device), layout.id.clone()),
            Response::Layout(layout.clone()),
        ));
        settle();
    }

    pub fn check_says(&self, device: &str, state: LayoutCheckState) {
        self.c.app.handle(Incoming::Reply(
            Tag::CheckStart(id(device)),
            Response::LayoutCheck(state),
        ));
        settle();
    }

    /// Where the middle of `key` is in the window, in pixels.
    pub fn key_at(&self, layout: &Layout, key: KeyId) -> (f32, f32) {
        key_at(&self.c.window, layout, key)
    }

    /// `<name>-<board>-<theme>.png`, and `-900x600` for the smallest window.
    pub fn shots(&self, name: &str) {
        let window = &self.c.window;
        for dark in [true, false] {
            let theme = if dark { "dark" } else { "light" };
            set_dark(window, dark);
            shot(&format!("{name}-{theme}"));
            resize(900, 600);
            shot(&format!("{name}-{theme}-900x600"));
            resize(WIDTH, HEIGHT);
        }
        set_dark(window, true);
        settle();
    }
}

/// Where the middle of `key` is in the window, in pixels: the stage tells its place.
pub fn key_at(window: &gui::MainWindow, layout: &Layout, key: KeyId) -> (f32, f32) {
    let [x, y, w, h] = layout.key(key).unwrap().rect;
    let stage = window.global::<Stage>();
    let picture = stage.get_picture().size();
    // The view of the stage begins 90 px over the free area, which lies between the bar, the head and the dock.
    let (over, under, bar, head, dock) = (90.0, 8.0, 52.0, 80.0, 196.0);
    let view = HEIGHT as f32 - bar - head - dock + over + under;
    let left = ((WIDTH as f32 - picture.width as f32) / 2.0).floor() + stage.get_board_x() as f32;
    let top = bar + head - over
        + ((view - picture.height as f32) / 2.0).floor()
        + (stage.get_lower() + stage.get_board_y()) as f32;
    let unit = stage.get_board_unit() as f32;
    (left + (x + w / 2.0) * unit, top + (y + h / 2.0) * unit)
}

/// The legends on the stage that are not empty, and the names of the keys that are chosen on it.
pub fn chosen_on_stage(window: &gui::MainWindow) -> Vec<String> {
    window
        .global::<Stage>()
        .get_keys()
        .iter()
        .filter(|k| k.selected)
        .map(|k| k.name.to_string())
        .collect()
}
