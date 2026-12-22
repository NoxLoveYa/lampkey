//! One preset: what the card shows of it, and its picture.

use led_core::{
    Layer, Layout,
    preset::{Kind, Preset},
};
use slint::Image;

use super::{
    super::{App, State, anim::with_layout},
    list::frame_of,
    on_keyboard,
};
use crate::{
    online::entries as online_entries,
    presets::{self, Entry, Fetch, Source},
    thumbs,
};

/// The stage's picture before the card has told its size.
pub(super) const PREVIEW_SIZE: (u32, u32) = (378, 126);

/// How the stage's picture is drawn: the size of its keys area in pixels, and the theme (unlit keys follow it).
#[derive(Clone, Copy)]
pub(super) struct PreviewSpec {
    pub(super) size: (u32, u32),
    pub(super) dark: bool,
}

/// What the stage draws for a preset: the keys of `layout` in the colors of `layers`.
pub(crate) struct Stage {
    pub(crate) layout: Layout,
    pub(crate) layers: Vec<Layer>,
    /// The keyboard lacks keys the preset paints: `layout` is the one it was made on, the layers as they are.
    as_made: bool,
}

/// `preset` as the stage shows it: on the keyboard shown (the sample keyboard when there is none), or as made when
/// the keyboard lacks painted keys (`docs/PRESETS.md` §4.1: it starts on "As made").
pub(super) fn stage_of(preset: &Preset, layout: Option<&Layout>) -> Stage {
    if let Some(made) = layout.and_then(|l| presets::as_made_layout(preset, l)) {
        return Stage {
            layout: made,
            layers: preset.layers.clone(),
            as_made: true,
        };
    }
    Stage {
        layout: with_layout(layout, Layout::clone),
        layers: on_keyboard(preset, layout).layers,
        as_made: false,
    }
}

/// The caption pill's two texts: "On your" + "Wooting 60HE+", "As made on" + "Wooting Two HE (ISO)".
pub(super) fn caption_of(
    preset: &Preset,
    stage: &Stage,
    layout: Option<&Layout>,
) -> (String, String) {
    if stage.as_made {
        let board = preset.layout.as_ref().and_then(|l| l.name.clone());
        return (
            "As made on".to_owned(),
            board.unwrap_or_else(|| stage.layout.model.clone()),
        );
    }
    match layout {
        Some(l) => ("On your".to_owned(), l.model.clone()),
        None => ("On a".to_owned(), "sample keyboard".to_owned()),
    }
}

/// The aspect of the stage's keys before there is a picture to say it.
pub(super) const DEFAULT_ASPECT: f32 = 3.0;

/// A layout's width over its height.
pub(super) fn aspect_of(layout: &Layout) -> f32 {
    let [w, h] = layout.size;
    if w > 0.0 && h > 0.0 {
        w / h
    } else {
        DEFAULT_ASPECT
    }
}

pub(super) fn draw_keys(layout: &Layout, colors: &[led_core::Rgb], spec: PreviewSpec) -> Image {
    thumbs::draw_keys(layout, colors, spec.size.0, spec.size.1, spec.dark)
}

/// What the detail card shows.
pub(super) struct Detail {
    pub(super) broken: bool,
    pub(super) title: String,
    pub(super) chip: String,
    pub(super) subline: String,
    pub(super) facts_label: &'static str,
    pub(super) facts_text: String,
    pub(super) note: String,
    pub(super) note_ok: bool,
    pub(super) note_warn: bool,
    pub(super) desc: String,
    pub(super) tags: Vec<String>,
    pub(super) reactive: bool,
    pub(super) preview: Image,
    pub(super) caption_lead: String,
    pub(super) caption_board: String,
    pub(super) aspect: f32,
    pub(super) moving: bool,
    pub(super) add_label: String,
    pub(super) can_add: bool,
    pub(super) can_try: bool,
    pub(super) can_review: bool,
    pub(super) can_delete: bool,
    pub(super) can_export: bool,
}

/// What the Add and Try buttons say and whether they are on, for a preset of `kind` (here or only in the index).
/// `usable` is false when something else rules both out (the preset needs a newer app, or is not here and no network
/// is known).
pub(super) fn actions(s: &State, kind: Kind, usable: bool) -> (String, bool, bool) {
    let draft = s.draft.as_ref();
    let room = usable && draft.is_some_and(|d| kind == Kind::Profile || d.can_add());
    let label = match (kind, draft) {
        (Kind::Effect, Some(d)) => format!("Add to {}", d.profile().name),
        _ => "Add to profiles".to_owned(),
    };
    (label, room, usable)
}

/// An online preset that is not downloaded: what the index tells, and how its download stands.
pub(super) fn remote_detail(
    s: &State,
    entry: &Entry,
    remote: &presets::Remote,
    preview: PreviewSpec,
) -> Detail {
    let index = &remote.index;
    let newer = index.needs_newer_app()
        || matches!(
            &remote.fetch,
            Fetch::Failed(crate::online::Failure::Newer(_))
        );
    let compat = presets::compat(&online_entries::keyed(index), s.layout.as_ref());
    let (note, note_ok, note_warn) = match &remote.fetch {
        Fetch::Failed(failure) => (failure.text(), false, true),
        Fetch::Downloading(_) => ("Downloading…".to_owned(), false, false),
        _ if newer => (
            "Made by a newer led-setter. Update the app to use it.".to_owned(),
            false,
            true,
        ),
        _ if s.presets.online.offline() => ("Not downloaded yet".to_owned(), false, true),
        _ => (compat.text, compat.ok, compat.warn),
    };
    let reachable = !(s.presets.online.offline() && !matches!(remote.fetch, Fetch::Downloading(_)));
    let (add_label, can_add, can_try) = actions(s, index.kind, reachable && !newer);
    let (facts_label, facts_text) = online_entries::detail_facts(index);
    // The index's still: the keys as made, always on the layout the frame is on.
    let frame = frame_of(index);
    let (preview, aspect, board) = match &frame {
        Some((layout, colors)) => (
            draw_keys(layout, colors, preview),
            aspect_of(layout),
            layout.model.clone(),
        ),
        None => (Image::default(), DEFAULT_ASPECT, String::new()),
    };
    Detail {
        broken: false,
        title: index.name.clone(),
        chip: entry.source.label().to_owned(),
        subline: online_entries::subline(index),
        facts_label,
        facts_text,
        note,
        note_ok,
        note_warn,
        desc: index.description.clone().unwrap_or_default(),
        tags: index.tags.clone(),
        reactive: false,
        preview,
        caption_lead: "As made on".to_owned(),
        caption_board: board,
        aspect,
        moving: false,
        add_label,
        can_add,
        can_try,
        // The keys are only known once the file is here.
        can_review: false,
        can_delete: false,
        can_export: false,
    }
}

pub(super) fn detail_of(s: &State, entry: &Entry, preview: PreviewSpec) -> Detail {
    if let (Err(_), Some(remote)) = (&entry.item, &entry.online) {
        return remote_detail(s, entry, remote, preview);
    }
    let layout = s.layout.as_ref();
    let chip = entry.source.label().to_owned();
    let can_delete = entry.source == Source::Yours;
    let preset = match &entry.item {
        Ok(preset) => preset,
        Err(why) => {
            return Detail {
                broken: true,
                title: entry.title.clone(),
                chip,
                subline: String::new(),
                facts_label: "Layers",
                facts_text: String::new(),
                note: if why.newer {
                    "Made by a newer led-setter. Update the app to use it.".to_owned()
                } else {
                    format!("This file can't be used: {}", why.why)
                },
                note_ok: false,
                note_warn: true,
                desc: String::new(),
                tags: Vec::new(),
                reactive: false,
                preview: Image::default(),
                caption_lead: String::new(),
                caption_board: String::new(),
                aspect: DEFAULT_ASPECT,
                moving: false,
                add_label: String::new(),
                can_add: false,
                can_try: false,
                can_review: false,
                can_delete,
                can_export: false,
            };
        }
    };
    let compat = presets::compat(preset, layout);
    let stage = stage_of(preset, layout);
    let colors = thumbs::still(&stage.layout, &stage.layers);
    let (caption_lead, caption_board) = caption_of(preset, &stage, layout);
    let (add_label, can_add, can_try) = actions(s, preset.kind, true);
    let (facts_label, facts_text) = presets::detail_facts(preset);
    Detail {
        broken: false,
        title: preset.name.clone(),
        chip,
        subline: presets::subline(preset.kind, preset.meta.author.as_deref()),
        facts_label,
        facts_text,
        note: compat.text,
        note_ok: compat.ok,
        note_warn: compat.warn,
        desc: preset.meta.description.clone().unwrap_or_default(),
        tags: preset.meta.tags.clone(),
        reactive: presets::is_reactive(preset),
        preview: draw_keys(&stage.layout, &colors, preview),
        caption_lead,
        caption_board,
        aspect: aspect_of(&stage.layout),
        moving: thumbs::moves(&stage.layers),
        add_label,
        can_add,
        can_try,
        // The window can be asked for even when no key is missing, to see or change where the keys go.
        can_review: can_add && layout.is_some() && preset.needs_mapping(),
        can_delete,
        can_export: true,
    }
}

impl State {
    /// The selected preset as the stage shows it while the Presets view is up and it moves: the picture of the detail
    /// card plays it. `playing` is the key already playing: it keeps playing, so its stage is not worked out again
    /// (it comes back `None`).
    pub(crate) fn playing_preset(&self, playing: Option<&str>) -> Option<(String, Option<Stage>)> {
        if !self.screen.shows_presets() || self.presets.paused {
            return None;
        }
        let key = self.presets.selected.clone()?;
        if playing == Some(key.as_str()) {
            return Some((key, None));
        }
        let preset = self.presets.entry(&key)?.preset()?;
        let stage = stage_of(preset, self.layout.as_ref());
        thumbs::moves(&stage.layers).then_some((key, Some(stage)))
    }
}

impl App {
    /// The size of the stage's keys area, as the card told it, and the theme the unlit keys are drawn for.
    pub(crate) fn preset_preview_size(&self) -> (u32, u32) {
        self.with_presets(|m| (m.get_preview_w(), m.get_preview_h()))
            .filter(|&(w, h)| w >= 1.0 && h >= 1.0)
            .map_or(PREVIEW_SIZE, |(w, h)| {
                (w.round().min(2048.0) as u32, h.round().min(2048.0) as u32)
            })
    }

    pub(crate) fn preset_preview_dark(&self) -> bool {
        self.with_model(|m| m.get_dark()).unwrap_or(true)
    }

    pub(crate) fn show_preset_preview(&self, image: Image) {
        self.with_presets(|m| m.set_preview(image));
    }

    pub(super) fn toggle_paused(&self) {
        let paused = {
            let mut s = self.state.borrow_mut();
            s.presets.paused = !s.presets.paused;
            s.presets.paused
        };
        self.with_presets(|m| m.set_paused(paused));
        self.sync_presets_ui();
    }

    pub(super) fn selected_preset(&self) -> Option<(Entry, Preset)> {
        let s = self.state.borrow();
        let entry = s.presets.entry(s.presets.selected.as_deref()?)?;
        let preset = entry.preset()?.clone();
        Some((entry.clone(), preset))
    }

    // ---- Add ----
}
