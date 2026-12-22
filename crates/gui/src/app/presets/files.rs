//! Export, import and delete.

use led_core::preset::Preset;

use super::super::{App, looks::file_name};
use crate::{
    Prompt,
    host::export_file_name,
    presets::{self, Source},
};

impl App {
    pub(super) fn export_selected(&self) {
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        self.write_preset_file(&preset);
    }

    /// Asks where to write `preset` and writes it, as a shareable file.
    pub(super) fn write_preset_file(&self, preset: &Preset) -> bool {
        if let Err(e) = preset.validate_for_sharing() {
            self.show_error(&format!("Couldn't export “{}”: {e}", preset.name));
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

    pub(super) fn import_file(&self) {
        let Some(path) = self.host.pick_open() else {
            return;
        };
        let parsed = presets::read_limited(&path)
            .map_err(|e| e.to_string())
            .and_then(|json| {
                Preset::parse(&json, led_core::profile::PROFILE_JSON_LIMIT)
                    .map_err(|e| e.to_string())
            });
        match parsed {
            Ok(preset) => {
                self.add_preset(preset);
            }
            Err(e) => self.show_error(&format!("Couldn't read {}: {e}", file_name(&path))),
        }
    }

    pub(super) fn delete_selected(&self) {
        let Some((key, name)) = ({
            let s = self.state.borrow();
            s.presets
                .selected
                .as_deref()
                .and_then(|k| s.presets.entry(k))
                .filter(|e| e.source == Source::Yours)
                .map(|e| (e.key.clone(), e.title.clone()))
        }) else {
            return;
        };
        self.state.borrow_mut().presets.deleting = Some(key);
        self.open_prompt(
            Prompt::DeletePreset,
            &format!("Delete “{name}”?"),
            "The preset file is removed for good. Profiles and layers made from it stay as they are.",
            "Delete",
            "",
            true,
        );
    }

    pub(crate) fn delete_preset_confirmed(&self) {
        let entry = {
            let mut s = self.state.borrow_mut();
            let key = s.presets.deleting.take();
            key.and_then(|k| s.presets.entry(&k).cloned())
        };
        let (Some(entry), Some(store)) = (entry, self.store()) else {
            return;
        };
        match store.delete(&entry) {
            Ok(()) => {
                self.reload_yours();
                self.sync_presets_ui();
                self.toast(&format!("Deleted {}", entry.title));
            }
            Err(e) => self.show_error(&format!("Couldn't delete {}: {e}", entry.title)),
        }
    }

    // ---- Save as preset ----
}
