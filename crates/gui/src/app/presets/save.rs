//! "Save as preset".

use led_core::{
    Layer, Profile,
    preset::{self, MAX_DESCRIPTION_CHARS, MAX_TAGS, Preset},
};
use slint::SharedString;

use super::super::{App, anim::with_layout};
use crate::{
    REPO_URL, Screen,
    draft::Draft,
    presets::{self, Field, Form, Subject},
    thumbs,
};

/// The picture in the Save dialog's strip, at twice the 120 x 40 it is shown at.
pub(super) const SAVE_THUMB: (u32, u32) = (240, 80);

/// What the Save dialog was opened on, as it was then.
pub(super) struct SaveCtx {
    whole: Option<Profile>,
    layer: Option<Layer>,
    what: i32,
    /// The name the dialog suggested: a change of subject replaces it only while it is untouched.
    default_name: String,
    tags: Vec<String>,
    /// Opened from the inspector: the layer only, 440 px wide, saved for every profile (`docs/LIGHTING.md` §3.7).
    layer_only: bool,
}

impl App {
    pub(super) fn open_save(&self, what: i32) {
        let (whole, layer) = {
            let s = self.state.borrow();
            let id = if s.screen == Screen::Looks {
                s.looks.selected.as_ref()
            } else {
                s.active.as_ref()
            };
            let whole = if id == s.active.as_ref() {
                s.draft.as_ref().map(|d| d.profile().clone())
            } else {
                id.and_then(|id| s.session.look(id)).cloned()
            };
            let layer = s.draft.as_ref().and_then(Draft::selected_layer).cloned();
            (whole, layer)
        };
        let layer_only = what == 1 && layer.is_some();
        let what = match (what, &whole, &layer) {
            (1, _, Some(_)) | (_, None, Some(_)) => 1,
            _ => 0,
        };
        if whole.is_none() && layer.is_none() {
            self.show_error("The profile is still loading. Try again in a moment.");
            return;
        }
        let author = self.store().map(|s| s.author()).unwrap_or_default();
        let ctx = SaveCtx {
            layer_only,
            what,
            default_name: String::new(),
            tags: Vec::new(),
            whole,
            layer,
        };
        self.state.borrow_mut().presets.save = Some(ctx);
        self.preset_models.save_tags.set_vec(Vec::new());
        self.with_presets(|m| {
            m.set_save_layer_only(layer_only);
            m.set_save_author(author.as_str().into());
            m.set_save_desc(SharedString::new());
            m.set_save_tag_text(SharedString::new());
            m.set_save_error(SharedString::new());
        });
        self.save_subject_changed(true);
        self.clear_save_errors();
        self.save_edited();
        self.with_presets(|m| m.set_save_open(true));
    }

    /// The subject (whole or layer) is set: its sentences, the suggested name and the picture follow.
    pub(super) fn save_subject_changed(&self, force_name: bool) {
        let layout = self.state.borrow().layout.clone();
        let (what, whole, layer, previous, layer_only) = {
            let s = self.state.borrow();
            let Some(ctx) = s.presets.save.as_ref() else {
                return;
            };
            (
                ctx.what,
                ctx.whole.clone(),
                ctx.layer.clone(),
                ctx.default_name.clone(),
                ctx.layer_only,
            )
        };
        let (name, layers): (String, Vec<Layer>) = match (what, &whole, &layer) {
            (1, _, Some(l)) => (crate::layer_view::title(l), vec![l.clone()]),
            (_, Some(p), _) => (p.name.clone(), p.layers.clone()),
            _ => return,
        };
        let keys = preset::used_keys(&layers);
        let note = match (keys.is_empty(), layout.as_ref(), what) {
            (true, _, 1) => "Works on any keyboard. This layer paints no keys and has no mask.",
            (true, _, _) => "Works on any keyboard. This profile paints no keys and has no mask.",
            (false, Some(_), _) => "The keys it paints are saved with your keyboard's layout.",
            (false, None, _) => "Connect a keyboard to save the keys it paints.",
        };
        let note = match (&layer, layer_only) {
            (Some(l), true) => {
                presets::layer_save_note(l, layout.as_ref().map(|l| l.model.as_str()))
            }
            _ => note.to_owned(),
        };
        let thumb = with_layout(layout.as_ref(), |l| {
            let colors = thumbs::still(l, &layers);
            thumbs::draw(l, &colors, SAVE_THUMB.0, SAVE_THUMB.1)
        });
        let whole_text = whole
            .as_ref()
            .map(|p| {
                format!(
                    "{} · {}",
                    p.name,
                    presets::count(p.layers.len(), "layer", "layers")
                )
            })
            .unwrap_or_default();
        let layer_text = layer.as_ref().map(presets::effect_line).unwrap_or_default();
        self.with_presets(|m| {
            m.set_save_what(what);
            m.set_save_whole(whole_text.as_str().into());
            m.set_save_layer(layer_text.as_str().into());
            m.set_save_layer_ok(layer.is_some());
            m.set_save_note(note.as_str().into());
            m.set_save_thumb(thumb);
            if force_name || m.get_save_name().as_str() == previous {
                m.set_save_name(name.as_str().into());
            }
        });
        if let Some(ctx) = self.state.borrow_mut().presets.save.as_mut() {
            ctx.default_name = name;
        }
    }

    pub(super) fn save_pick(&self, what: i32) {
        {
            let mut s = self.state.borrow_mut();
            let Some(ctx) = s.presets.save.as_mut() else {
                return;
            };
            let has = if what == 1 {
                ctx.layer.is_some()
            } else {
                ctx.whole.is_some()
            };
            if !has {
                return;
            }
            ctx.what = what;
        }
        self.save_subject_changed(false);
    }

    pub(super) fn clear_save_errors(&self) {
        self.with_presets(|m| {
            m.set_save_name_error(SharedString::new());
            m.set_save_author_error(SharedString::new());
            m.set_save_desc_error(SharedString::new());
            m.set_save_tags_error(SharedString::new());
            m.set_save_error(SharedString::new());
        });
    }

    /// A field changed: the counter is current and the old errors are gone.
    pub(super) fn save_edited(&self) {
        self.clear_save_errors();
        self.with_presets(|m| {
            let n = m.get_save_desc().chars().count();
            m.set_save_desc_count(format!("{n} of {MAX_DESCRIPTION_CHARS}").into());
        });
    }

    pub(super) fn save_tags_written(&self) {
        let tags = self
            .state
            .borrow()
            .presets
            .save
            .as_ref()
            .map(|c| c.tags.clone())
            .unwrap_or_default();
        self.preset_models.save_tags.set_vec(
            tags.iter()
                .map(|t| t.as_str().into())
                .collect::<Vec<SharedString>>(),
        );
    }

    /// The tag box changed: it keeps lowercase letters, digits and `-`, and a comma or space ends the tag.
    pub(super) fn save_tag_edited(&self, text: &str) {
        if let Some(done) = text.strip_suffix([',', ' ']) {
            return self.save_tag_add(done);
        }
        let typed = presets::tag_typing(text);
        if typed != text {
            self.with_presets(|m| m.set_save_tag_text(typed.as_str().into()));
        }
    }

    pub(super) fn save_tag_add(&self, text: &str) {
        let tag = presets::tag_typing(text.trim());
        let tag = tag.trim_matches('-');
        self.with_presets(|m| m.set_save_tag_text(SharedString::new()));
        if tag.is_empty() {
            return;
        }
        let full = {
            let mut s = self.state.borrow_mut();
            let Some(ctx) = s.presets.save.as_mut() else {
                return;
            };
            if ctx.tags.iter().any(|t| t == tag) {
                false
            } else if ctx.tags.len() >= MAX_TAGS {
                true
            } else {
                ctx.tags.push(tag.to_owned());
                false
            }
        };
        self.save_tags_written();
        self.with_presets(|m| {
            m.set_save_tags_error(if full {
                format!("At most {MAX_TAGS} tags.").into()
            } else {
                SharedString::new()
            });
        });
    }

    /// `index` -1 is the last tag (Backspace in the empty box).
    pub(super) fn save_tag_remove(&self, index: i32) {
        {
            let mut s = self.state.borrow_mut();
            let Some(ctx) = s.presets.save.as_mut() else {
                return;
            };
            let at = usize::try_from(index).unwrap_or(ctx.tags.len().saturating_sub(1));
            if at < ctx.tags.len() {
                ctx.tags.remove(at);
            }
        }
        self.save_tags_written();
        self.with_presets(|m| m.set_save_tags_error(SharedString::new()));
    }

    /// The preset the dialog describes, or the error shown at the field to blame.
    pub(super) fn save_built(&self) -> Option<Preset> {
        let (form, typing) = self.with_presets(|m| {
            let form = Form {
                name: m.get_save_name().to_string(),
                author: m.get_save_author().to_string(),
                description: m.get_save_desc().to_string(),
                tags: Vec::new(),
            };
            (form, m.get_save_tag_text().to_string())
        })?;
        let (what, whole, layer, tags, layout) = {
            let s = self.state.borrow();
            let ctx = s.presets.save.as_ref()?;
            (
                ctx.what,
                ctx.whole.clone(),
                ctx.layer.clone(),
                ctx.tags.clone(),
                s.layout.clone(),
            )
        };
        // A tag typed and not yet ended with a comma or a space is still part of what was written.
        let mut tags = tags;
        let typing = presets::tag_typing(typing.trim());
        let typing = typing.trim_matches('-');
        if !typing.is_empty() && !tags.iter().any(|t| t == typing) {
            tags.push(typing.to_owned());
        }
        let form = Form { tags, ..form };
        let subject = match (what, &whole, &layer) {
            (1, _, Some(layer)) => Subject::Layer(layer),
            (_, Some(profile), _) => Subject::Profile(profile),
            _ => return None,
        };
        match presets::build(subject, &form, layout.as_ref()) {
            Ok(preset) => Some(preset),
            Err((field, text)) => {
                self.clear_save_errors();
                self.with_presets(|m| {
                    let text = SharedString::from(text.as_str());
                    match field {
                        Field::Name => m.set_save_name_error(text),
                        Field::Author => m.set_save_author_error(text),
                        Field::Description => m.set_save_desc_error(text),
                        Field::Tags => m.set_save_tags_error(text),
                        Field::Other => m.set_save_error(text),
                    }
                });
                None
            }
        }
    }

    pub(super) fn save_commit(&self) {
        let Some(preset) = self.save_built() else {
            return;
        };
        let Some(store) = self.store() else {
            self.with_presets(|m| m.set_save_error("Couldn't find the presets folder.".into()));
            return;
        };
        let layer_only = self
            .state
            .borrow()
            .presets
            .save
            .as_ref()
            .is_some_and(|c| c.layer_only);
        match store.save(&preset) {
            Ok(entry) => {
                if let Some(author) = &preset.meta.author {
                    store.set_author(author);
                }
                self.close_save();
                self.reload_yours();
                self.state.borrow_mut().presets.selected = Some(entry.key);
                self.sync_presets_ui();
                self.toast(&if layer_only {
                    format!("Saved {} · in all profiles", preset.name)
                } else {
                    format!("Saved {} to Yours", preset.name)
                });
            }
            Err(e) => {
                self.with_presets(|m| m.set_save_error(format!("Couldn't save: {e}").into()));
            }
        }
    }

    pub(super) fn save_export(&self) {
        let Some(preset) = self.save_built() else {
            return;
        };
        if self.write_preset_file(&preset) {
            if let (Some(author), Some(store)) = (&preset.meta.author, self.store()) {
                store.set_author(author);
            }
            self.close_save();
        }
    }

    pub(super) fn close_save(&self) {
        self.state.borrow_mut().presets.save = None;
        self.with_presets(|m| {
            m.set_save_open(false);
            m.set_save_layer_only(false);
        });
    }

    pub(super) fn save_share_help(&self) {
        let url = format!("{REPO_URL}/blob/main/presets/README.md");
        if let Err(e) = self.host.open_url(&url) {
            self.show_error(&format!("Couldn't open the link: {e}"));
        }
    }

    // ---- Wiring ----
}
