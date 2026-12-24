//! Presets as files: export, import, rename and delete.

use std::{fs, path::Path};

use led_core::{preset::Preset, profile::PROFILE_JSON_LIMIT};
use slint::{ComponentHandle, SharedString};

use super::super::{App, looks::file_name};
use crate::{
    Icons, LedIcons, MenuRow, PresetsUi, Screen,
    host::export_file_name,
    presets::{self, Entry, Source},
};

/// What a menu of a preset does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Do {
    Use,
    Customise,
    See,
    Keep,
    AddLayer,
    ChooseKeys,
    Export,
    Rename,
    Delete,
}

impl Do {
    /// The row of the menu, enabled and with nothing said below its name.
    pub(super) fn row(self, icons: &Icons<'_>, own: &LedIcons<'_>) -> MenuRow {
        let (text, icon) = match self {
            Do::Use => ("Use", own.get_kbd()),
            Do::Customise => ("Customise", icons.get_sliders()),
            Do::See => ("See it", icons.get_eye()),
            Do::Keep => ("Save to My looks", icons.get_bookmark()),
            Do::AddLayer => ("Add as a layer", icons.get_layers()),
            Do::ChooseKeys => ("Choose keys", own.get_kbd()),
            Do::Export => ("Export", icons.get_download()),
            Do::Rename => ("Rename", icons.get_edit()),
            Do::Delete => ("Delete", icons.get_trash()),
        };
        MenuRow {
            text: text.into(),
            icon,
            gap: self == Do::Delete,
            ..MenuRow::default()
        }
    }
}

/// The menu of a card of Yours. A file that cannot be read can only go.
fn own_menu(entry: &Entry) -> &'static [Do] {
    if entry.item.is_ok() {
        &[Do::Rename, Do::Export, Do::Delete]
    } else {
        &[Do::Delete]
    }
}

impl App {
    fn preset_entry(&self, key: &str) -> Option<Entry> {
        self.state.borrow().presets.entry(key).cloned()
    }

    /// The "..." menu of the card `key`.
    pub(super) fn own_rows(&self, key: Option<&str>) -> Vec<MenuRow> {
        let (Some(entry), Some(window)) = (
            key.and_then(|k| self.preset_entry(k)),
            self.window.upgrade(),
        ) else {
            return Vec::new();
        };
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
        own_menu(&entry)
            .iter()
            .map(|d| d.row(&icons, &own))
            .collect()
    }

    /// A row of the menu of the card whose menu opened last.
    pub(super) fn own_picked(&self, row: i32) {
        let menu = self.state.borrow().presets.page.menu.clone();
        let Some(entry) = menu.and_then(|k| self.preset_entry(&k)) else {
            return;
        };
        let what = usize::try_from(row)
            .ok()
            .and_then(|i| own_menu(&entry).get(i));
        if let Some(&what) = what {
            self.do_with(what, &entry);
        }
    }

    pub(in crate::app) fn do_with_key(&self, what: Do, key: &str) {
        if let Some(entry) = self.preset_entry(key) {
            self.do_with(what, &entry);
        }
    }

    pub(super) fn do_with(&self, what: Do, entry: &Entry) {
        let choose = || self.state.borrow_mut().presets.selected = Some(entry.key.clone());
        match (what, entry.preset()) {
            (Do::Use, _) => {
                choose();
                self.use_selected();
            }
            (Do::Customise, _) => self.go(Screen::Customise),
            (Do::See, _) => {
                self.open_preset(&entry.key);
            }
            (Do::Keep, _) => {
                choose();
                self.save_selected();
            }
            (Do::AddLayer, Some(preset)) => self.add_as_layer(preset),
            (Do::ChooseKeys, _) => self.choose_keys(),
            (Do::Export, Some(preset)) => {
                self.write_preset_file(preset);
            }
            (Do::Rename, Some(_)) => {
                self.state.borrow_mut().presets.renaming = Some(entry.key.clone());
                self.with_page(|ui| {
                    ui.set_rename_text(entry.title.as_str().into());
                    ui.set_rename_error(SharedString::new());
                    ui.set_rename_open(true);
                });
            }
            (Do::Delete, _) if entry.source == Source::Yours => {
                self.state.borrow_mut().presets.deleting = Some(entry.key.clone());
                self.with_page(|ui| {
                    ui.set_delete_title(format!("Delete {}?", entry.title).into());
                    ui.set_delete_open(true);
                });
            }
            _ => {}
        }
    }

    /// Asks where to write `preset` and writes it, as a shareable file.
    pub(super) fn write_preset_file(&self, preset: &Preset) -> bool {
        if let Err(e) = preset.validate_for_sharing() {
            self.show_error(&format!("Couldn't export {}: {e}", preset.name));
            return false;
        }
        let Some(path) = self.host.pick_save(&export_file_name(&preset.name)) else {
            return false;
        };
        match preset
            .to_json()
            .map_err(std::io::Error::other)
            .and_then(|json| catalog::write_atomic(&path, json.as_bytes()))
        {
            Ok(()) => {
                self.toast(&format!("Exported to {}", file_name(&path)));
                true
            }
            Err(e) => {
                self.show_error(&format!("Couldn't write {}: {e}", file_name(&path)));
                false
            }
        }
    }

    /// "Import a preset": the file joins Yours, which shows it.
    pub(super) fn import_file(&self) {
        let Some(path) = self.host.pick_open() else {
            return;
        };
        let name = file_name(&path);
        let parsed = presets::read_limited(&path)
            .map_err(|e| e.to_string())
            .and_then(|json| Preset::parse(&json, PROFILE_JSON_LIMIT).map_err(|e| e.to_string()));
        let preset = match parsed {
            Ok(preset) => preset,
            Err(e) => return self.show_error(&format!("Couldn't read {name}: {e}")),
        };
        let Some(store) = self.store() else {
            return self.show_error("Couldn't find the presets folder.");
        };
        match store.save(&preset) {
            Ok(entry) => {
                self.yours_saved(entry.clone());
                self.show_all();
                self.show_source(Source::Yours);
                self.sync_presets_ui();
                self.toast(&format!("Imported {}", entry.title));
            }
            Err(e) => self.show_error(&format!("Couldn't import {name}: {e}")),
        }
    }

    pub(super) fn rename_done(&self) {
        let key = self.state.borrow().presets.renaming.clone();
        let (Some(entry), Some(store)) = (key.and_then(|k| self.preset_entry(&k)), self.store())
        else {
            return;
        };
        let name = self
            .with_page(|ui| ui.get_rename_text())
            .unwrap_or_default();
        match store.rename(&entry, &name) {
            Ok(renamed) => {
                self.with_page(|ui| ui.set_rename_open(false));
                self.yours_saved(renamed);
                self.sync_presets_ui();
            }
            Err(e) => {
                self.with_page(|ui| ui.set_rename_error(e.to_string().into()));
            }
        }
    }

    pub(super) fn delete_done(&self) {
        self.with_page(|ui| ui.set_delete_open(false));
        let key = self.state.borrow_mut().presets.deleting.take();
        let (Some(entry), Some(store)) = (key.and_then(|k| self.preset_entry(&k)), self.store())
        else {
            return;
        };
        // The file as it is, so that Undo brings back also one that cannot be read. One too large to be a preset is
        // not held in memory.
        let kept = entry.file.clone().and_then(|file| {
            let small = fs::metadata(&file).is_ok_and(|m| m.len() <= PROFILE_JSON_LIMIT as u64);
            let bytes = small.then(|| fs::read(&file).ok()).flatten()?;
            Some((file, bytes))
        });
        if let Err(e) = store.delete(&entry) {
            return self.show_error(&format!("Couldn't delete {}: {e}", entry.title));
        }
        let at = |s: &crate::app::State| s.presets.page.keys.iter().position(|k| *k == entry.key);
        let at = at(&self.state.borrow());
        self.yours_removed(&entry.key);
        self.sync_presets_ui();
        if self.state.borrow().screen == Screen::Preset {
            self.go(Screen::Presets);
        } else if let Some(at) = at {
            // The card with the focus is gone: the one that took its place gets it.
            let last = self.state.borrow().presets.page.keys.len() as i32 - 1;
            self.with_page(|ui| ui.set_next(last.min(at as i32)));
        }
        let text = format!("{} deleted", entry.title);
        match kept {
            Some((file, bytes)) => self.toast_with(&text, "Undo", move |app| {
                app.bring_back(&entry, &file, &bytes);
            }),
            None => self.toast(&text),
        }
    }

    /// Undo of a delete: the preset is saved again (its file may get a `-2` suffix when the name was taken).
    fn save_again(&self, preset: &Preset) {
        let Some(store) = self.store() else {
            return;
        };
        match store.save(preset) {
            Ok(entry) => {
                self.yours_saved(entry);
                self.sync_presets_ui();
                self.toast(&format!("Restored {}", preset.name));
            }
            Err(e) => self.show_error(&format!("Couldn't restore {}: {e}", preset.name)),
        }
    }

    /// Undo of a delete: the file under its old name, or as a new one when that is taken by now.
    fn bring_back(&self, entry: &Entry, file: &Path, bytes: &[u8]) {
        if let (true, Some(preset)) = (file.exists(), entry.preset()) {
            return self.save_again(preset);
        }
        let written = if file.exists() {
            Err(std::io::ErrorKind::AlreadyExists.into())
        } else {
            catalog::write_atomic(file, bytes)
        };
        match written {
            Ok(()) => {
                self.yours_saved(entry.clone());
                self.sync_presets_ui();
            }
            Err(e) => self.show_error(&format!("Couldn't restore {}: {e}", entry.title)),
        }
    }

    pub(super) fn with_page<R>(&self, f: impl FnOnce(&PresetsUi<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        Some(f(&window.global::<PresetsUi>()))
    }
}
