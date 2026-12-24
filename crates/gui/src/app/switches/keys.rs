//! The page "Keys with other switches": keys are chosen on the stage, and each choice of a switch for them goes to the
//! keyboard at once.

use std::{collections::BTreeSet, rc::Rc};

use led_core::{
    DeviceId, KeyDef, KeyId, Layout, Rgb, device::DeviceEntry, ipc::Request,
    switches::SwitchSetting,
};
use slint::{ModelRc, VecModel};

use super::{Target, count_text};
use crate::{
    KeyboardGroup, KeyboardPage, KeyboardUi,
    app::{
        App, Tag,
        area::on,
        stage::{Source, StageInput, StageView},
    },
    geometry, sample,
    selection::Selection,
    switches::{assign, lists},
};

/// The light of a key that has another switch than the board, so it is seen on the dark keyboard.
const DIFFERS: Rgb = Rgb::new(0x6e, 0x69, 0x63);
/// A group names its keys up to this many, and this many groups are shown.
const NAMED_KEYS: usize = 4;
const GROUPS: usize = 3;

/// The page while it is on show: the setting of the board as the daemon has it, or will have it in a moment.
pub(super) struct Keys {
    device: DeviceId,
    /// The switch under each physical key: the space bar is one key, stored as `Space`.
    layout: Rc<Layout>,
    /// The layout of the board; `layout` is made from it.
    layout_id: String,
    pub(super) draft: SwitchSetting,
    pub(super) selection: Selection,
    pointer: (f32, f32),
}

fn key_name(key: &KeyDef) -> &str {
    match key.id {
        KeyId::Space => "Space bar",
        _ => &key.label,
    }
}

/// The names of `keys`, or how many there are.
pub(in crate::app) fn group_keys(layout: &Layout, keys: &[KeyId]) -> String {
    if keys.len() > NAMED_KEYS {
        return count_text(keys.len());
    }
    let names: Vec<&str> = layout
        .keys
        .iter()
        .filter(|k| keys.contains(&k.id))
        .map(key_name)
        .collect();
    names.join(", ")
}

/// The pointer or a key on the stage chooses keys. True when the screen has something new to show.
pub(in crate::app) fn choose(
    selection: &mut Selection,
    pointer: &mut (f32, f32),
    layout: &Layout,
    input: StageInput,
) -> bool {
    match input {
        StageInput::Down {
            at, shift, ctrl, ..
        } => {
            *pointer = at;
            selection.press(at, shift || ctrl);
            false
        }
        StageInput::Move { at, pressed, .. } => {
            *pointer = at;
            pressed && selection.drag_to(layout, at) || selection.is_boxing()
        }
        StageInput::Up { at } => {
            *pointer = at;
            selection.release(layout);
            true
        }
        StageInput::Act(key) => {
            selection.toggle(key);
            true
        }
        StageInput::Leave | StageInput::Cursor(_) => false,
    }
}

/// The box being dragged over the keys.
pub(in crate::app) fn show_box(ui: &KeyboardUi<'_>, selection: &Selection, pointer: (f32, f32)) {
    ui.set_boxing(selection.is_boxing());
    if let Some((x1, y1, x2, y2)) = selection.box_corners(pointer) {
        ui.set_box_x(x1.min(x2));
        ui.set_box_y(y1.min(y2));
        ui.set_box_w((x2 - x1).abs());
        ui.set_box_h((y2 - y1).abs());
    }
}

impl App {
    pub(in crate::app) fn wire_switch_keys(&self, ui: &KeyboardUi<'_>) {
        on!(self, ui, on_keys_none, |a| a.on_keys(|k| {
            k.selection.clear();
            true
        }));
        on!(self, ui, on_keys_choose_switch, |a| a.choose_for_keys());
        on!(self, ui, on_keys_same, |a| a.keys_same());
        on!(self, ui, on_group_clicked, |a, i| a
            .keys_choose_group(i as usize));
    }

    /// "Some keys differ" in the list of switches.
    pub(super) fn some_keys_differ(&self) {
        let device = self
            .with_ctl(|c| match c.picker.as_ref()?.target {
                Target::Board(ref device) => Some(device.clone()),
                Target::Keys => None,
            })
            .flatten();
        self.close_switch_picker();
        if let Some(device) = device {
            self.open_switch_keys(&device);
        }
    }

    /// Asks for the layout in use, then the page opens on it.
    fn open_switch_keys(&self, device: &DeviceId) {
        if self
            .with_ctl(|c| c.keys_waiting = Some(device.clone()))
            .is_none()
        {
            return;
        }
        self.send(
            Request::GetLayout {
                device: device.clone(),
                layout_id: None,
            },
            Tag::SwitchLayout(device.clone()),
        );
    }

    pub(crate) fn switch_layout_arrived(&self, device: &DeviceId, layout: Layout) {
        let wanted = self
            .with_ctl(|c| c.keys_waiting.take_if(|w| w == device))
            .flatten();
        let (Some(_), Some(entry)) = (wanted, self.entry(device)) else {
            return;
        };
        let keys = Keys {
            device: device.clone(),
            layout_id: layout.id.clone(),
            layout: Rc::new(geometry::whole_keys(&layout)),
            draft: assign::draft_of(entry.switch.as_deref()),
            selection: Selection::default(),
            pointer: (0.0, 0.0),
        };
        self.with_ctl(|c| c.keys = Some(keys));
        self.sync_switch_keys();
        self.open_task(KeyboardPage::Keys, device);
    }

    pub(in crate::app) fn close_switch_keys(&self) {
        self.with_ctl(|c| {
            c.keys = None;
            c.keys_waiting = None;
        });
        if self.page() == KeyboardPage::Keys {
            self.set_page(KeyboardPage::Setup);
        }
    }

    /// The setting or the layout of the board changed.
    pub(in crate::app) fn keys_device_changed(&self, entry: &DeviceEntry) {
        let same_layout = self
            .with_ctl(|c| {
                let keys = c.keys.as_mut().filter(|k| k.device == entry.id)?;
                keys.draft = assign::draft_of(entry.switch.as_deref());
                let id = entry.layout.as_ref().map(|l| l.id.as_str());
                Some(id == Some(keys.layout_id.as_str()))
            })
            .flatten();
        match same_layout {
            Some(true) => self.sync_switch_keys(),
            // The keys on show are not the keys of the board any more.
            Some(false) => self.close_switch_keys(),
            None => {}
        }
    }

    pub(in crate::app) fn keys_device_removed(&self, id: &DeviceId) {
        let shown = self
            .with_ctl(|c| c.keys.as_ref().is_some_and(|k| &k.device == id))
            .unwrap_or(false);
        if shown {
            self.close_switch_keys();
        }
    }

    /// The daemon refused a setting: the page shows what the board has.
    pub(super) fn keys_refused(&self) {
        let device = self
            .with_ctl(|c| c.keys.as_ref().map(|k| k.device.clone()))
            .flatten();
        if let Some(entry) = device.and_then(|d| self.entry(&d)) {
            self.keys_device_changed(&entry);
        }
    }

    /// The keyboard with the chosen keys; the keys that differ already are lighter.
    pub(in crate::app) fn keys_stage(&self) -> StageView {
        let guard = self.switches.borrow();
        let keys = guard.as_ref().and_then(|c| c.keys.as_ref());
        let layout = keys.map_or_else(|| Rc::new(sample::ansi_60(false)), |k| k.layout.clone());
        let differing: BTreeSet<KeyId> = keys
            .iter()
            .flat_map(|k| assign::differing(&k.draft))
            .map(|(key, _)| key)
            .collect();
        let differs = |id| differing.contains(&id);
        let colors = layout
            .keys
            .iter()
            .map(|k| if differs(k.id) { DIFFERS } else { Rgb::BLACK })
            .collect();
        StageView {
            source: Source::Colors { layout, colors },
            selected: keys
                .map(|k| k.selection.keys().iter().copied().collect())
                .unwrap_or_default(),
            interactive: true,
            name: "Keyboard, choose keys".into(),
            ..StageView::default()
        }
    }

    pub(in crate::app) fn keys_input(&self, input: StageInput) {
        self.on_keys(|k| choose(&mut k.selection, &mut k.pointer, &k.layout, input));
    }

    /// Runs `f` on the page; shows it again when `f` says something changed.
    fn on_keys(&self, f: impl FnOnce(&mut Keys) -> bool) {
        if self.with_ctl(|c| c.keys.as_mut().map(f)).flatten() == Some(true) {
            self.sync_switch_keys();
        }
    }

    fn sync_switch_keys(&self) {
        let guard = self.switches.borrow();
        let Some(k) = guard.as_ref().and_then(|c| c.keys.as_ref()) else {
            return;
        };
        let count = k.selection.keys().len();
        let groups = assign::groups(&k.draft);
        let rows: Vec<KeyboardGroup> = groups
            .iter()
            .take(GROUPS)
            .map(|g| KeyboardGroup {
                keys: group_keys(&k.layout, &g.keys).into(),
                switch: g.name.as_str().into(),
            })
            .collect();
        let more = groups.len().saturating_sub(GROUPS);
        self.with_keyboard_ui(|ui| {
            ui.set_keys_title(
                match count {
                    0 => "No keys selected".into(),
                    n => format!("{} selected", count_text(n)),
                }
                .into(),
            );
            ui.set_keys_line(
                match k.draft.id.as_str() {
                    assign::NONE_ID => "All other keys have no correction.".into(),
                    _ => format!("All other keys use {}.", k.draft.name),
                }
                .into(),
            );
            ui.set_keys_chosen(count as i32);
            ui.set_keys_differ(
                assign::differing(&k.draft).any(|(key, _)| k.selection.keys().contains(&key)),
            );
            ui.set_keys_groups(ModelRc::new(VecModel::from(rows)));
            ui.set_keys_more(match more {
                0 => "".into(),
                n => format!("and {n} more").into(),
            });
            show_box(ui, &k.selection, k.pointer);
        });
        drop(guard);
        self.refresh_stage();
    }

    /// "Choose a switch": the list, for the chosen keys.
    fn choose_for_keys(&self) {
        let count = self
            .with_ctl(|c| c.keys.as_ref().map(|k| k.selection.keys().len()))
            .flatten()
            .unwrap_or(0);
        if count > 0 {
            let title = match count {
                1 => "Which switch has this key?".to_owned(),
                n => format!("Which switch do these {n} keys have?"),
            };
            self.show_picker(Target::Keys, title, false);
        }
    }

    pub(super) fn keys_switch_picked(&self, pick: Option<&lists::Entry>) {
        let name = pick.map_or(assign::NONE_NAME, |e| e.name.as_str());
        self.change_keys(
            |k| assign::assign(&mut k.draft, k.selection.keys(), pick),
            |keys| format!("{keys}: {name}"),
        );
    }

    /// "Same as the others": the chosen keys have the switch of the board again.
    fn keys_same(&self) {
        self.change_keys(
            |k| assign::clear(&mut k.draft, k.selection.keys()),
            |keys| format!("{keys}: same as the others"),
        );
    }

    /// Changes the setting for the chosen keys: one `SetSwitch` with the whole of it, and a message with "Undo".
    fn change_keys(&self, change: impl FnOnce(&mut Keys), said: impl FnOnce(String) -> String) {
        let changed = self
            .with_ctl(|c| {
                let k = c.keys.as_mut()?;
                let before = assign::simplify(k.draft.clone());
                change(k);
                let after = assign::simplify(k.draft.clone());
                let chosen: Vec<KeyId> = k.selection.keys().iter().copied().collect();
                let keys = group_keys(&k.layout, &chosen);
                (before != after).then(|| (k.device.clone(), before, after, keys))
            })
            .flatten();
        let Some((device, before, after, keys)) = changed else {
            return;
        };
        self.sync_switch_keys();
        self.send_switch(device.clone(), after);
        self.toast_undo_switch(device.clone(), &said(keys), move |app| {
            app.on_keys(|k| {
                if k.device == device {
                    k.draft = assign::draft_of(before.as_ref());
                }
                true
            });
            app.undo_switch(device, before);
        });
    }

    /// A group of "Already different": its keys are chosen on the keyboard.
    fn keys_choose_group(&self, i: usize) {
        self.on_keys(|k| {
            let Some(group) = assign::groups(&k.draft).into_iter().nth(i) else {
                return false;
            };
            k.selection.clear();
            for key in group.keys {
                k.selection.toggle(key);
            }
            true
        });
    }
}
