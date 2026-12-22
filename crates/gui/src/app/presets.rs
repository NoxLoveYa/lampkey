//! Presets: the Presets view (Built in and Yours), Add, Try on keyboard, Save as preset, Import and Export, and the
//! gallery's Presets tab (`docs/PRESETS.md` §4). What a preset is and how it is stored is in `crate::presets`; this
//! file is the screen's behaviour. Nothing here asks the daemon for a preset: files are the GUI's, and a profile
//! preset reaches the daemon as a plain profile (`ImportProfile`), an effect preset as a layer of the draft.

use std::{collections::HashMap, rc::Rc};

use led_core::{
    DeviceId, EffectKind, Layer, Layout, Profile, ProfileId,
    ipc::Request,
    preset::{self, Kind, MAX_DESCRIPTION_CHARS, MAX_TAGS, Preset},
};
use slint::{ComponentHandle, Image, Model as _, ModelRc, SharedString, VecModel};

use super::{
    App, MapRequest, MapTarget, State, Tag,
    anim::with_layout,
    area::Area,
    layer_presets,
    looks::{file_name, unique_name},
    online::{self, Intent, OnlineState},
};
use crate::{
    LayerPresetRow, MainWindow, PresetRow, PresetsModel, Prompt, REPO_URL, Screen,
    draft::Draft,
    host::export_file_name,
    online::entries as online_entries,
    presets::{self, Entry, Fetch, Field, Filter, Form, Source, Store, Subject},
    reference_layout, thumbs,
};

/// A picture in a row of the Presets view.
const LIST_SIZE: (u32, u32) = (152, 68);
/// A picture in a row of the gallery's Presets tab (`docs/LIGHTING.md` §3.6).
pub const GALLERY_ROW_SIZE: (u32, u32) = (56, 24);
/// The stage's picture before the card has told its size.
const PREVIEW_SIZE: (u32, u32) = (378, 126);
/// The picture in the Save dialog's strip, at twice the 120 x 40 it is shown at.
const SAVE_THUMB: (u32, u32) = (240, 80);

#[derive(Default)]
pub(crate) struct Models {
    rows: Rc<VecModel<PresetRow>>,
    gallery: Rc<VecModel<PresetRow>>,
    tag_options: Rc<VecModel<SharedString>>,
    tags: Rc<VecModel<SharedString>>,
    save_tags: Rc<VecModel<SharedString>>,
    /// The inspector's Preset menu (`layer_presets`).
    pub(super) layer_presets: Rc<VecModel<LayerPresetRow>>,
    pub(super) other_colors: Rc<VecModel<LayerPresetRow>>,
    /// How many rows of `layer_presets` each group has (Yours, Downloaded, Built in).
    pub(super) group_counts: Rc<VecModel<i32>>,
}

/// A preset the keyboard shows for a moment (Try on keyboard).
struct Trying {
    key: String,
    name: String,
    /// The profile that was active: when another one is by the time Try ends, there is nothing to restore.
    active: ProfileId,
    /// What the keyboard showed before Try (`PresetsState::shown`, or the draft when its edits were about to go
    /// out); `None` when it showed the saved profile.
    restore: Option<Profile>,
}

/// What a row draws that costs something (its picture, and the "N keys to map" line), kept per row so a keystroke
/// in the search box does not draw every row again. Slint compares images by pointer: a row built from a cached
/// picture is equal to the one it replaces, so `sync_model` leaves it alone.
#[derive(Default)]
pub(crate) struct RowArt {
    /// The id of the layout the pictures were drawn for; another one empties the cache.
    layout: Option<String>,
    rows: HashMap<String, (Image, SharedString)>,
    /// Pictures drawn so far: the tests read it to see that a second pass draws nothing.
    pub(crate) draws: usize,
}

/// More than this many cached rows: stale ones (an index that was replaced) go. The online list has at most 2048.
const ART_LIMIT: usize = 4096;

impl RowArt {
    /// The layout shown changed: what was drawn for the old one is of no use.
    fn for_layout(&mut self, layout: Option<&Layout>) {
        let id = layout.map(|l| l.id.clone());
        if self.layout != id {
            self.layout = id;
            self.rows.clear();
        }
        if self.rows.len() > ART_LIMIT {
            self.rows.clear();
        }
    }

    /// The files of Yours were read again: those may have other content under the same name.
    pub(crate) fn forget_yours(&mut self) {
        self.rows.retain(|key, _| !key.starts_with("yours/"));
    }

    /// The picture (`size` pixels) and the warning of `entry`'s row on `layout`.
    fn of(
        &mut self,
        entry: &Entry,
        layout: Option<&Layout>,
        size: (u32, u32),
    ) -> (Image, SharedString) {
        if entry.item.is_err() && entry.online.is_none() {
            return (Image::default(), SharedString::new());
        }
        // A file that arrived or an index that was replaced is another picture under the same key. The size is the
        // tail, so `forget_yours` still finds the key by its head.
        let key = match &entry.online {
            Some(r) => format!(
                "{}#{}#{}@{}x{}",
                entry.key,
                r.index.sha256,
                entry.item.is_ok(),
                size.0,
                size.1
            ),
            None => format!("{}@{}x{}", entry.key, size.0, size.1),
        };
        if let Some(hit) = self.rows.get(&key) {
            return hit.clone();
        }
        let to_map = |preset: &Preset| layout.map_or(0, |l| presets::to_map(preset, l));
        let (thumb, to_map) = match (&entry.item, &entry.online) {
            (Ok(preset), _) => {
                let shown = on_keyboard(preset, layout);
                let thumb = with_layout(layout, |l| {
                    let colors = thumbs::still(l, &shown.layers);
                    thumbs::draw(l, &colors, size.0, size.1)
                });
                (thumb, to_map(preset))
            }
            // From the index alone: the file is not here.
            (Err(_), Some(remote)) => (
                frame_picture(&remote.index, size),
                to_map(&online_entries::keyed(&remote.index)),
            ),
            (Err(_), None) => unreachable!("an unusable file returned above"),
        };
        self.draws += 1;
        let warn = match to_map {
            0 => SharedString::new(),
            n => format!("{} to map", presets::count(n, "key", "keys")).into(),
        };
        self.rows.insert(key, (thumb.clone(), warn.clone()));
        (thumb, warn)
    }
}

/// What the Save dialog was opened on, as it was then.
struct SaveCtx {
    whole: Option<Profile>,
    layer: Option<Layer>,
    what: i32,
    /// The name the dialog suggested: a change of subject replaces it only while it is untouched.
    default_name: String,
    tags: Vec<String>,
    /// Opened from the inspector: the layer only, 440 px wide, saved for every profile (`docs/LIGHTING.md` §3.7).
    layer_only: bool,
}

#[derive(Default)]
pub(crate) struct PresetsState {
    builtin: Vec<Entry>,
    yours: Vec<Entry>,
    /// The key of the preset the detail shows; always one of the rows when there are any.
    pub(super) selected: Option<String>,
    filter: Filter,
    /// "Any tag" first, then every tag of the presets.
    tag_options: Vec<String>,
    pub(crate) paused: bool,
    trying: Option<Trying>,
    /// The entry of Yours the delete prompt asks about.
    deleting: Option<String>,
    save: Option<SaveCtx>,
    /// The Online group: the list, and where each file is.
    pub(super) online: OnlineState,
    /// The profile the daemon was last told to show as a preview, while it is still what the keyboard shows (the
    /// preview of the draft, or a Try that was stopped). `None`: the keyboard shows the saved profile. Set when a
    /// preview goes out, cleared whenever the daemon's draft ends (`drop_pending_preview`).
    pub(crate) shown: Option<Profile>,
    art: RowArt,
    /// What the inspector's Preset menu lists now, so a slider drag does not build or write the same rows again.
    pub(super) layer_menu: layer_presets::Shown,
    /// How many times Yours was read from its folder.
    yours_reads: u64,
}

impl PresetsState {
    /// The presets on this computer: built in, Yours and downloaded.
    pub(super) fn local(&self) -> [&[Entry]; 3] {
        [&self.builtin, &self.yours, &self.online.entries]
    }

    /// Counts up whenever the files behind `local` are read or rebuilt again.
    fn generation(&self) -> u64 {
        self.yours_reads + self.online.generation()
    }

    /// The Preset menu's lists for an effect of `kind`: built again only for another kind or other files. Returns
    /// which of the two lists changed.
    pub(super) fn refresh_layer_menu(&mut self, kind: Option<EffectKind>) -> (bool, bool) {
        let generation = self.generation();
        let local = [&self.builtin[..], &self.yours, &self.online.entries];
        self.layer_menu.refresh(local, kind, generation)
    }

    pub(super) fn entry(&self, key: &str) -> Option<&Entry> {
        self.builtin
            .iter()
            .chain(&self.yours)
            .chain(&self.online.entries)
            .find(|e| e.key == key)
    }
}

/// The row with `key` shows `pct` percent of a download: the bar moves, nothing else is built again.
pub(super) fn sync_row(models: &Models, key: &str, pct: i32) {
    for (i, mut row) in models.rows.iter().enumerate() {
        if row.key == key {
            row.progress = pct;
            models.rows.set_row_data(i, row);
            return;
        }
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

/// The area `presets`: `ui/presets`.
pub(crate) struct Presets;

/// The area `preset`, one preset opened: `ui/preset`.
pub(crate) struct PresetPage;

impl Area for Presets {
    fn wire(&self, app: &App, _: &MainWindow) {
        app.presets_init();
    }

    fn opened(&self, app: &App, from: Screen) {
        if !from.shows_presets() {
            app.presets_opened();
        }
    }

    fn closed(&self, app: &App, to: Screen) {
        if !to.shows_presets() {
            app.presets_left();
        }
    }

    fn profiles_changed(&self, app: &App) {
        app.profile_state_changed();
    }
}

impl Area for PresetPage {
    fn opened(&self, app: &App, from: Screen) {
        Presets.opened(app, from);
    }

    fn closed(&self, app: &App, to: Screen) {
        Presets.closed(app, to);
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Presets)
    }
}

/// `preset` with its keys placed on the keyboard shown (the sample keyboard when there is none).
fn on_keyboard(preset: &Preset, layout: Option<&Layout>) -> Preset {
    with_layout(layout, |l| {
        presets::mapped(preset, l).unwrap_or_else(|_| preset.clone())
    })
}

fn row(
    entry: &Entry,
    layout: Option<&Layout>,
    selected: bool,
    size: (u32, u32),
    art: &mut RowArt,
) -> PresetRow {
    let (thumb, warn) = art.of(entry, layout, size);
    let mut row = PresetRow {
        yours: entry.source == Source::Yours,
        key: entry.key.as_str().into(),
        name: entry.title.as_str().into(),
        sub: SharedString::new(),
        warn,
        state: SharedString::new(),
        thumb,
        heading: SharedString::new(),
        selected,
        unusable: false,
        progress: -1,
    };
    match (&entry.item, &entry.online) {
        (Ok(preset), _) => row.sub = presets::sub_line(preset).into(),
        (Err(_), Some(remote)) => row.sub = online_entries::sub_line(&remote.index).into(),
        (Err(why), None) => {
            row.state = if why.newer {
                "Needs a newer app"
            } else {
                "Can't read"
            }
            .into();
            row.unusable = true;
        }
    }
    if let Some(remote) = &entry.online {
        match &remote.fetch {
            Fetch::Cached | Fetch::Ready => row.state = "✓ Downloaded".into(),
            Fetch::Downloading(pct) => row.progress = i32::from(*pct),
            Fetch::Failed(failure) => {
                row.state = failure.state().into();
                row.unusable = matches!(failure, crate::online::Failure::Newer(_));
            }
            Fetch::Idle => {}
        }
        if remote.index.needs_newer_app() {
            row.state = "Needs a newer app".into();
            row.unusable = true;
        }
    }
    row
}

/// The thumbnail the index describes: `frame` on the layout the preset was made on (the reference keyboard when it
/// names none). Empty when this build does not know the layout or the frame does not fit it.
pub(super) fn frame_picture(index: &led_core::preset_index::IndexEntry, size: (u32, u32)) -> Image {
    match frame_of(index) {
        Some((layout, colors)) => thumbs::draw(&layout, &colors, size.0, size.1),
        None => Image::default(),
    }
}

/// The layout the index's `frame` is on, with the frame's colors; `None` when this build does not know the layout or
/// the frame does not fit it.
fn frame_of(index: &led_core::preset_index::IndexEntry) -> Option<(Layout, Vec<led_core::Rgb>)> {
    let id = index
        .layout
        .as_deref()
        .unwrap_or(reference_layout::REFERENCE);
    let layout = reference_layout::load(id)?;
    let colors = index.frame_colors();
    (colors.len() == layout.keys.len()).then_some((layout, colors))
}

/// The rows of `entries`, each group opened by a heading with its count. `keep` filters; the selection marks one;
/// `online` is what the group of online presets is called (the gallery's tab lists only the downloaded ones).
fn rows_of<'a>(
    groups: [&'a [Entry]; 3],
    keep: impl Fn(&Entry) -> bool,
    layout: Option<&Layout>,
    selected: Option<&str>,
    online: &str,
    art: &mut RowArt,
) -> (Vec<PresetRow>, Vec<&'a Entry>) {
    let mut rows = Vec::new();
    let mut shown = Vec::new();
    for group in groups {
        let first = rows.len();
        for entry in group.iter().filter(|e| keep(e)) {
            rows.push(row(
                entry,
                layout,
                selected == Some(entry.key.as_str()),
                LIST_SIZE,
                art,
            ));
            shown.push(entry);
        }
        let count = rows.len() - first;
        if let Some(r) = rows.get_mut(first) {
            let source = match shown[first].source {
                Source::Online => online,
                other => other.label(),
            };
            r.heading = format!("{}  {count}", source.to_uppercase()).into();
        }
    }
    (rows, shown)
}

/// The rows of the gallery's Presets tab (`docs/LIGHTING.md` §3.6): every local effect preset, grouped by effect in
/// the order of the tiles, each group opened by a heading ("WAVE  9"). In a group Yours come first, then the
/// downloaded ones, then the built-in ones, each by name.
fn gallery_rows(
    builtin: &[Entry],
    yours: &[Entry],
    downloaded: &[Entry],
    layout: Option<&Layout>,
    art: &mut RowArt,
) -> Vec<PresetRow> {
    let mut rows = Vec::new();
    for kind in EffectKind::ALL {
        let first = rows.len();
        for group in [yours, downloaded, builtin] {
            let mut of_kind: Vec<(&Entry, &Layer)> = group
                .iter()
                .filter_map(|e| {
                    let preset = e.preset().filter(|p| p.kind == Kind::Effect)?;
                    let layer = preset.layers.first()?;
                    (layer.effect.kind() == kind).then_some((e, layer))
                })
                .collect();
            of_kind.sort_by_cached_key(|(e, _)| e.title.to_lowercase());
            for (entry, layer) in of_kind {
                let mut r = row(entry, layout, false, GALLERY_ROW_SIZE, art);
                // "3 colors · 1.2×", without the author and the keys to map: the tab is a pick list.
                r.sub = presets::row_facts(layer).into();
                r.warn = SharedString::new();
                rows.push(r);
            }
        }
        let count = rows.len() - first;
        if let Some(r) = rows.get_mut(first) {
            r.heading = format!("{}  {count}", kind.label().to_uppercase()).into();
        }
    }
    rows
}

/// How the stage's picture is drawn: the size of its keys area in pixels, and the theme (unlit keys follow it).
#[derive(Clone, Copy)]
struct PreviewSpec {
    size: (u32, u32),
    dark: bool,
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
fn stage_of(preset: &Preset, layout: Option<&Layout>) -> Stage {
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
fn caption_of(preset: &Preset, stage: &Stage, layout: Option<&Layout>) -> (String, String) {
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
const DEFAULT_ASPECT: f32 = 3.0;

/// A layout's width over its height.
fn aspect_of(layout: &Layout) -> f32 {
    let [w, h] = layout.size;
    if w > 0.0 && h > 0.0 {
        w / h
    } else {
        DEFAULT_ASPECT
    }
}

fn draw_keys(layout: &Layout, colors: &[led_core::Rgb], spec: PreviewSpec) -> Image {
    thumbs::draw_keys(layout, colors, spec.size.0, spec.size.1, spec.dark)
}

/// What the detail card shows.
struct Detail {
    broken: bool,
    title: String,
    chip: String,
    subline: String,
    facts_label: &'static str,
    facts_text: String,
    note: String,
    note_ok: bool,
    note_warn: bool,
    desc: String,
    tags: Vec<String>,
    reactive: bool,
    preview: Image,
    caption_lead: String,
    caption_board: String,
    aspect: f32,
    moving: bool,
    add_label: String,
    can_add: bool,
    can_try: bool,
    can_review: bool,
    can_delete: bool,
    can_export: bool,
}

/// What the Add and Try buttons say and whether they are on, for a preset of `kind` (here or only in the index).
/// `usable` is false when something else rules both out (the preset needs a newer app, or is not here and no network
/// is known).
fn actions(s: &State, entry: &Entry, kind: Kind, usable: bool) -> (String, bool, bool) {
    let draft = s.draft.as_ref();
    let room = usable && draft.is_some_and(|d| kind == Kind::Profile || d.can_add());
    let label = match (kind, draft) {
        (Kind::Effect, Some(d)) => format!("Add to {}", d.profile().name),
        _ => "Add to profiles".to_owned(),
    };
    let tried = s.presets.trying.as_ref().map(|t| &t.key) == Some(&entry.key);
    (label, room, room && !tried)
}

/// An online preset that is not downloaded: what the index tells, and how its download stands.
fn remote_detail(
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
    let (add_label, can_add, can_try) = actions(s, entry, index.kind, reachable && !newer);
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

fn detail_of(s: &State, entry: &Entry, preview: PreviewSpec) -> Detail {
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
    let (add_label, can_add, can_try) = actions(s, entry, preset.kind, true);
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

/// Everything the Presets view and the gallery tab show.
struct View {
    rows: Vec<PresetRow>,
    gallery: Vec<PresetRow>,
    tag_options: Vec<String>,
    tag: i32,
    fit_label: String,
    fit_enabled: bool,
    empty: String,
    filtered: bool,
    detail: Option<Detail>,
    trying: Option<String>,
    online: online::OnlineView,
    /// "ONLINE  0" over the note of an Online group that has no rows.
    online_heading: String,
    /// The selection had to move to a row that is shown (a filter hid the selected one).
    selection_moved: bool,
}

fn build_view(s: &mut State, preview: PreviewSpec, now: Option<u64>) -> View {
    let layout = s.layout.clone();
    let layout = layout.as_ref();
    let p = &mut s.presets;
    p.art.for_layout(layout);
    let mut tag_options = vec!["Any tag".to_owned()];
    tag_options.extend(presets::all_tags(
        p.builtin.iter().chain(&p.yours).chain(&p.online.entries),
    ));
    // A tag no preset has any more is no filter.
    if let Some(tag) = &p.filter.tag
        && !tag_options.contains(tag)
    {
        p.filter.tag = None;
    }
    let tag = p
        .filter
        .tag
        .as_ref()
        .and_then(|t| tag_options.iter().position(|o| o == t))
        .unwrap_or(0) as i32;
    let filter = p.filter.clone();
    let selected = p.selected.clone();
    let (mut rows, shown) = rows_of(
        [&p.builtin, &p.yours, &p.online.entries],
        |e| presets::matches(e, &filter, layout),
        layout,
        selected.as_deref(),
        Source::Online.label(),
        &mut p.art,
    );
    // The selection stays on a row that is shown; else the first one is selected.
    let effective = selected
        .clone()
        .filter(|k| shown.iter().any(|e| &e.key == k))
        .or_else(|| shown.first().map(|e| e.key.clone()));
    for (r, e) in rows.iter_mut().zip(&shown) {
        r.selected = effective.as_deref() == Some(e.key.as_str());
    }
    let online_rows = shown.iter().any(|e| e.source == Source::Online);
    drop(shown);
    let selection_moved = selected.is_some() && selected != effective;
    p.selected = effective.clone();
    p.tag_options = tag_options.clone();

    // The gallery's tab: the effects that are here, by effect.
    let p = &mut s.presets;
    let [builtin, yours, downloaded] = [&p.builtin[..], &p.yours[..], &p.online.entries[..]];
    let gallery = gallery_rows(builtin, yours, downloaded, layout, &mut p.art);
    let narrowed = filter.kind.is_some()
        || filter.tag.is_some()
        || filter.fit
        || !filter.search.trim().is_empty();
    let empty = if rows.is_empty() {
        let search = filter.search.trim();
        if !narrowed {
            "Presets you save show up here.".to_owned()
        } else if search.is_empty() {
            "No presets match these filters.".to_owned()
        } else {
            format!("No presets match “{search}”.")
        }
    } else {
        String::new()
    };
    let detail = effective
        .as_deref()
        .and_then(|k| s.presets.entry(k))
        .map(|e| detail_of(s, e, preview));
    let online = online::view(&s.presets.online, now);
    // A search or a filter that hides every online row hides the note too.
    let online_heading = if !online_rows && !narrowed && !online.note.is_empty() {
        "ONLINE  0".to_owned()
    } else {
        String::new()
    };
    View {
        rows,
        gallery,
        tag_options,
        tag,
        fit_label: match layout {
            Some(l) => format!("Only presets that fit my {}", l.model),
            None => "Only presets that fit my keyboard".to_owned(),
        },
        fit_enabled: layout.is_some(),
        empty,
        filtered: narrowed,
        detail,
        trying: s.presets.trying.as_ref().map(|t| t.name.clone()),
        online,
        online_heading,
        selection_moved,
    }
}

impl App {
    pub(super) fn with_presets<R>(&self, f: impl FnOnce(&PresetsModel<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let model = window.global::<PresetsModel>();
        Some(f(&model))
    }

    pub(super) fn store(&self) -> Option<Store> {
        self.host.presets_dir().map(Store::new)
    }

    /// The presets folder is read, the models are handed to the screens, and the callbacks are wired.
    pub(crate) fn presets_init(&self) {
        {
            let mut s = self.state.borrow_mut();
            s.presets.builtin = presets::builtin();
            s.presets.online = OnlineState::new(presets::builtin_ids());
        }
        self.reload_yours();
        self.with_presets(|m| {
            m.set_rows(ModelRc::from(self.preset_models.rows.clone()));
            m.set_gallery_rows(ModelRc::from(self.preset_models.gallery.clone()));
            m.set_tag_options(ModelRc::from(self.preset_models.tag_options.clone()));
            m.set_tags(ModelRc::from(self.preset_models.tags.clone()));
            m.set_save_tags(ModelRc::from(self.preset_models.save_tags.clone()));
        });
        self.wire_presets();
        self.sync_presets_ui();
    }

    pub(super) fn reload_yours(&self) {
        let yours = self.store().map(|s| s.load()).unwrap_or_default();
        let mut s = self.state.borrow_mut();
        s.presets.yours = yours;
        s.presets.yours_reads += 1;
        s.presets.art.forget_yours();
    }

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

    /// Writes the lists and the detail of the Presets view and the gallery tab.
    pub(crate) fn sync_presets_ui(&self) {
        let preview = PreviewSpec {
            size: self.preset_preview_size(),
            dark: self.preset_preview_dark(),
        };
        let now = self.online_now();
        let view = {
            let mut s = self.state.borrow_mut();
            build_view(&mut s, preview, now)
        };
        // The detail the keyboard shows moved on to another preset: Try ends, and the view is built again for it.
        if view.selection_moved && self.state.borrow().presets.trying.is_some() {
            return self.stop_try();
        }
        super::sync_model(&self.preset_models.rows, view.rows);
        super::sync_model(&self.preset_models.gallery, view.gallery);
        super::sync_model(
            &self.preset_models.tag_options,
            view.tag_options
                .iter()
                .map(|t| SharedString::from(t.as_str()))
                .collect::<Vec<_>>(),
        );
        let detail = view.detail;
        self.preset_models.tags.set_vec(
            detail
                .as_ref()
                .map(|d| {
                    d.tags
                        .iter()
                        .map(|t| SharedString::from(t.as_str()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        );
        self.with_presets(|m| {
            m.set_tag(view.tag);
            m.set_fit_label(view.fit_label.as_str().into());
            m.set_fit_enabled(view.fit_enabled);
            m.set_empty(view.empty.as_str().into());
            m.set_filtered(view.filtered);
            m.set_online_age(view.online.age.as_str().into());
            m.set_online_busy(view.online.busy);
            m.set_online_banner_subject(view.online.banner_subject.as_str().into());
            m.set_online_banner_message(view.online.banner_message.as_str().into());
            let note = if view.online_heading.is_empty() {
                ""
            } else {
                view.online.note.as_str()
            };
            m.set_online_note(note.into());
            m.set_online_retry(view.online.retry && !view.online_heading.is_empty());
            m.set_online_heading(view.online_heading.as_str().into());
            m.set_trying(view.trying.is_some());
            m.set_trying_name(view.trying.unwrap_or_default().as_str().into());
            m.set_has_detail(detail.is_some());
            if let Some(d) = detail {
                m.set_broken(d.broken);
                m.set_title(d.title.as_str().into());
                m.set_chip(d.chip.as_str().into());
                m.set_subline(d.subline.as_str().into());
                m.set_facts_label(d.facts_label.into());
                m.set_facts_text(d.facts_text.as_str().into());
                m.set_note(d.note.as_str().into());
                m.set_note_ok(d.note_ok);
                m.set_note_warn(d.note_warn);
                m.set_desc(d.desc.as_str().into());
                m.set_reactive(d.reactive);
                m.set_preview(d.preview);
                m.set_caption_lead(d.caption_lead.as_str().into());
                m.set_caption_board(d.caption_board.as_str().into());
                m.set_preview_aspect(d.aspect);
                m.set_moving(d.moving);
                m.set_add_label(d.add_label.as_str().into());
                m.set_can_add(d.can_add);
                m.set_can_try(d.can_try);
                m.set_can_review(d.can_review);
                m.set_can_delete(d.can_delete);
                m.set_can_export(d.can_export);
            }
        });
        // The inspector's Preset menu lists the same files.
        self.sync_layer_presets();
        // What plays is rebuilt from what is selected now.
        self.state.borrow_mut().anim.reset();
        self.update_anim();
    }

    /// The folder is read again when the presets open.
    fn presets_opened(&self) {
        self.reload_yours();
        // Shows the list: with the Online group's list, or alone when there is none.
        self.online_opened();
    }

    /// Try ends when they are left.
    fn presets_left(&self) {
        self.stop_try();
        self.online_left();
    }

    /// The profiles or the draft changed (the active profile, a rename, an edit): what Add says follows.
    pub(crate) fn profile_state_changed(&self) {
        let stale = {
            let s = self.state.borrow();
            s.presets
                .trying
                .as_ref()
                .is_some_and(|t| s.active.as_ref() != Some(&t.active))
        };
        if stale {
            // The profile Try was on is gone: the daemon dropped its draft with it.
            self.state.borrow_mut().presets.trying = None;
        }
        if stale || self.state.borrow().screen.shows_presets() {
            self.sync_presets_ui();
        }
    }

    // ---- The toolbar and the list ----

    fn filters_changed(&self) {
        let Some((search, kind, tag, fit)) = self.with_presets(|m| {
            (
                m.get_search().to_string(),
                m.get_kind(),
                m.get_tag(),
                m.get_fit(),
            )
        }) else {
            return;
        };
        {
            let mut s = self.state.borrow_mut();
            let p = &mut s.presets;
            p.filter.search = search;
            p.filter.kind = match kind {
                1 => Some(Kind::Profile),
                2 => Some(Kind::Effect),
                _ => None,
            };
            p.filter.tag = usize::try_from(tag)
                .ok()
                .filter(|&i| i > 0)
                .and_then(|i| p.tag_options.get(i).cloned());
            p.filter.fit = fit;
        }
        self.sync_presets_ui();
        self.online_selection_changed();
    }

    fn clear_filters(&self) {
        self.state.borrow_mut().presets.filter = Filter::default();
        self.with_presets(|m| {
            m.set_search(SharedString::new());
            m.set_kind(0);
            m.set_tag(0);
            m.set_fit(false);
        });
        self.sync_presets_ui();
        self.online_selection_changed();
    }

    /// "Browse all presets" of the gallery: the Presets view, on effects.
    fn browse_effects(&self) {
        self.clear_filters();
        self.state.borrow_mut().presets.filter.kind = Some(Kind::Effect);
        self.with_presets(|m| m.set_kind(2));
        self.sync_presets_ui();
        self.go(Screen::Presets);
    }

    fn tag_clicked(&self, tag: &str) {
        let at = self
            .state
            .borrow()
            .presets
            .tag_options
            .iter()
            .position(|t| t == tag);
        if let Some(at) = at {
            self.with_presets(|m| m.set_tag(at as i32));
            self.filters_changed();
        }
    }

    fn select_preset(&self, key: &str) {
        let same = self.state.borrow().presets.selected.as_deref() == Some(key);
        if same {
            return;
        }
        // Another preset: the keyboard goes back to what it showed.
        self.stop_try();
        self.state.borrow_mut().presets.selected = Some(key.to_owned());
        self.sync_presets_ui();
        self.online_selection_changed();
    }

    fn toggle_paused(&self) {
        let paused = {
            let mut s = self.state.borrow_mut();
            s.presets.paused = !s.presets.paused;
            s.presets.paused
        };
        self.with_presets(|m| m.set_paused(paused));
        self.sync_presets_ui();
    }

    fn selected_preset(&self) -> Option<(Entry, Preset)> {
        let s = self.state.borrow();
        let entry = s.presets.entry(s.presets.selected.as_deref()?)?;
        let preset = entry.preset()?.clone();
        Some((entry.clone(), preset))
    }

    // ---- Add ----

    /// "Add" of the detail card, or "Keep" of the banner.
    pub(super) fn add_selected(&self) {
        if self.online_gate(Intent::Add) {
            return;
        }
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        // Try ends after the add, not before: a revert that is still on its way would replace a draft the add changed.
        self.add_preset(preset);
        self.stop_try();
    }

    /// "Review key mapping…" of the detail card: the mapping window for the selected preset on the keyboard shown,
    /// also when every key has a place already. Apply adds the preset as fitted.
    fn review_selected(&self) {
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        self.stop_try();
        let device = self.state.borrow().selected.clone();
        self.start_mapping(preset, device);
    }

    /// A preset of the gallery's tab: one layer into the draft.
    fn gallery_pick(&self, key: &str) {
        let preset = {
            let s = self.state.borrow();
            s.presets.entry(key).and_then(Entry::preset).cloned()
        };
        if let Some(preset) = preset {
            self.add_preset(preset);
        }
    }

    /// Adds `preset` for the selected keyboard: through the mapping window when keys need a place, else at once.
    pub(crate) fn add_preset(&self, preset: Preset) {
        let (layout, device) = {
            let s = self.state.borrow();
            (s.layout.clone(), s.selected.clone())
        };
        let Some(layout) = layout else {
            return self.finish_add(preset);
        };
        if presets::to_map(&preset, &layout) > 0 {
            return self.start_mapping(preset, device);
        }
        match presets::mapped(&preset, &layout) {
            Ok(mapped) => self.finish_add(mapped),
            Err(e) => self.show_error(&format!("Couldn't add the preset: {e}")),
        }
    }

    /// Opens the key mapping window for `preset`: it was made on its own layout, and the person places the keys the
    /// keyboards lack. The source is the keyboard shown when it has that layout, else the layout as data; the targets
    /// are the connected keyboards. Apply adds the mapped preset, Cancel adds nothing. Without a source layout the
    /// preset is added as it is, and the person is told.
    pub(crate) fn start_mapping(&self, preset: Preset, target_device: Option<DeviceId>) {
        let (source, targets, current) = {
            let s = self.state.borrow();
            let source = preset
                .layout
                .as_ref()
                .and_then(|l| match s.layout.as_ref() {
                    Some(shown) if shown.id == l.id => Some(shown.clone()),
                    _ => reference_layout::load(&l.id),
                });
            let mut targets = Vec::new();
            let mut current = None;
            for device in s.devices.iter().filter(|d| crate::devices::is_usable(d)) {
                let layout = device.layout.as_ref().and_then(|l| {
                    let shown = (s.selected.as_ref() == Some(&device.id))
                        .then(|| s.layout.clone())
                        .flatten();
                    shown.or_else(|| reference_layout::load(&l.id))
                });
                let Some(layout) = layout else { continue };
                if target_device.as_ref() == Some(&device.id) {
                    current = Some(targets.len());
                }
                targets.push(MapTarget {
                    name: device.name.clone(),
                    layout,
                });
            }
            // The keyboard Add checked is the one shown. When it is none of the usable ones (its device is gone or
            // its layout unknown to this build), it is still the one to fit, named after its device.
            if current.is_none()
                && let Some(layout) = s.layout.clone()
            {
                let name = s
                    .devices
                    .iter()
                    .find(|d| Some(&d.id) == target_device.as_ref())
                    .map_or_else(|| layout.model.clone(), |d| d.name.clone());
                current = Some(targets.len());
                targets.push(MapTarget { name, layout });
            }
            (source, targets, current)
        };
        let (Some(source), Some(current)) = (source, current) else {
            self.show_error("Key mapping unavailable for this layout");
            return self.finish_add(preset);
        };
        let request = MapRequest {
            name: preset.name.clone(),
            layers: preset.layers.clone(),
            source,
            targets,
            current,
            confirm: match preset.kind {
                Kind::Profile => "Add profile",
                Kind::Effect => "Add layer",
            }
            .to_owned(),
        };
        let weak = self.me.clone();
        self.open_mapping(request, move |fitted| {
            let (Some(app), Some(fitted)) = (weak.upgrade(), fitted) else {
                return;
            };
            match fitted.apply(&preset.layers) {
                Ok(layers) => app.finish_add(Preset { layers, ..preset }),
                Err(e) => app.show_error(&format!("Couldn't add the preset: {e}")),
            }
        });
    }

    /// `preset` has its keys on the keyboard now: a profile preset becomes a profile, an effect preset a layer.
    fn finish_add(&self, preset: Preset) {
        match preset.kind {
            Kind::Profile => self.add_profile(preset),
            Kind::Effect => self.add_effect(preset),
        }
    }

    fn add_profile(&self, preset: Preset) {
        let mut file = preset.to_profile_file();
        {
            let s = self.state.borrow();
            let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
            file.name = unique_name(&names, &file.name);
        }
        match file.to_json() {
            Ok(json) => self.send(Request::ImportProfile { json }, Tag::AddPreset),
            Err(e) => self.show_error(&format!("Couldn't add the preset: {e}")),
        }
    }

    /// The daemon made the profile of a preset: it is selected in Profiles, and the toast offers to use it.
    pub(crate) fn preset_added(&self, profile: Profile) {
        let (id, name) = (profile.id.clone(), profile.name.clone());
        self.profile_added(profile, false);
        self.toast_with(
            &format!("Added {name} to profiles"),
            "Use now",
            move |app| app.pick_profile_id(id),
        );
    }

    fn add_effect(&self, preset: Preset) {
        let name = preset.name.clone();
        let Ok(layer) = preset.into_layer() else {
            return;
        };
        let added = self.with_draft(|d| (d.add_preset_layer(layer), d.profile().name.clone()));
        let (done, profile) = match added {
            None => {
                self.show_error("The profile is still loading. Try again in a moment.");
                return;
            }
            Some(added) => added,
        };
        if !done {
            self.show_error("A profile has at most 16 layers. Remove one to add another.");
            return;
        }
        self.state.borrow_mut().paint.color_index = 0;
        self.pull_picker_from_layer();
        // Before the view changes: leaving it ends Try, and that must see the layer as an edit that goes out
        // (reverting would replace the draft with the saved profile and lose it).
        self.edited(true);
        self.with_model(|m| m.set_gallery_open(false));
        self.go(Screen::Lighting);
        if let Some(at) = self.with_draft(|d| d.selected()).flatten() {
            self.focus_layer_row(at);
        }
        self.toast(&format!("Added {name} to {profile}"));
    }

    // ---- Try on keyboard ----

    pub(super) fn try_selected(&self) {
        if self.online_gate(Intent::Try) {
            return;
        }
        let Some((entry, preset)) = self.selected_preset() else {
            return;
        };
        // One try at a time; another preset first gives the keyboard back.
        self.stop_try();
        let trial = {
            let s = self.state.borrow();
            match (s.draft.as_ref(), s.active.clone()) {
                (Some(draft), Some(active)) => {
                    // What the keyboard shows now, which the trial is built on and Stop gives back. Edits that
                    // were about to go out (Apply live) are what it would show a moment later.
                    let restore = if s.outbox.is_pending() {
                        Some(draft.profile().clone())
                    } else {
                        s.presets.shown.clone()
                    };
                    let base = restore.as_ref().unwrap_or_else(|| draft.saved());
                    let on_board = on_keyboard(&preset, s.layout.as_ref());
                    Some(
                        presets::trial_profile(base, &on_board)
                            .map(|profile| (profile, active, restore)),
                    )
                }
                _ => None,
            }
        };
        let (profile, active, restore) = match trial {
            None => {
                self.show_error("The profile is still loading. Try again in a moment.");
                return;
            }
            Some(None) => {
                self.show_error("A profile has at most 16 layers. Remove one to try another.");
                return;
            }
            Some(Some(trial)) => trial,
        };
        self.drop_pending_preview();
        self.state.borrow_mut().gate.sent();
        self.send(Request::PreviewProfile(profile), Tag::Preview);
        self.state.borrow_mut().presets.trying = Some(Trying {
            key: entry.key,
            name: entry.title,
            active,
            restore,
        });
        self.sync_presets_ui();
    }

    /// Gives the keyboard back what it showed before Try: the profile it was showing as a preview, else the saved
    /// profile. The GUI's draft was never touched by Try, and `revert_profile` would replace it, so while the draft
    /// has edits the saved profile goes out as a preview too, and the edits stay.
    pub(crate) fn stop_try(&self) {
        let Some(trying) = self.state.borrow_mut().presets.trying.take() else {
            return;
        };
        let (same, pending, saved_if_dirty) = {
            let s = self.state.borrow();
            (
                s.active.as_ref() == Some(&trying.active),
                // Edits made while Try was up (Keep adds a layer) that are about to go out: they win.
                s.draft
                    .as_ref()
                    .filter(|_| s.outbox.is_pending())
                    .map(|d| d.profile().clone()),
                s.draft
                    .as_ref()
                    .filter(|d| d.is_dirty())
                    .map(|d| d.saved().clone()),
            )
        };
        if same {
            match (pending.or(trying.restore), saved_if_dirty) {
                (Some(shown), _) | (None, Some(shown)) => self.preview_on_keyboard(shown),
                (None, None) => self.revert_profile(),
            }
        }
        self.sync_presets_ui();
    }

    /// Sends `profile` as the daemon's preview and remembers that the keyboard shows it.
    fn preview_on_keyboard(&self, profile: Profile) {
        self.drop_pending_preview();
        self.state.borrow_mut().gate.sent();
        self.send(Request::PreviewProfile(profile.clone()), Tag::Preview);
        self.state.borrow_mut().presets.shown = Some(profile);
    }

    /// "Keep" of the banner: adds the preset on the keyboard. Selecting another preset ends Try, so it is the one.
    fn try_keep(&self) {
        let tried = {
            let s = self.state.borrow();
            s.presets.trying.as_ref().map(|t| t.key.clone())
        };
        match tried {
            Some(key) if self.state.borrow().presets.selected.as_ref() == Some(&key) => {
                self.add_selected();
            }
            Some(_) => self.stop_try(),
            None => {}
        }
    }

    // ---- Export, import, delete ----

    fn export_selected(&self) {
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        self.write_preset_file(&preset);
    }

    /// Asks where to write `preset` and writes it, as a shareable file.
    fn write_preset_file(&self, preset: &Preset) -> bool {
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

    fn import_file(&self) {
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
                self.stop_try();
                self.add_preset(preset);
            }
            Err(e) => self.show_error(&format!("Couldn't read {}: {e}", file_name(&path))),
        }
    }

    fn delete_selected(&self) {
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
                self.stop_try();
                self.reload_yours();
                self.sync_presets_ui();
                self.toast(&format!("Deleted {}", entry.title));
            }
            Err(e) => self.show_error(&format!("Couldn't delete {}: {e}", entry.title)),
        }
    }

    // ---- Save as preset ----

    fn open_save(&self, what: i32) {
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
                s.looks.detail.clone().filter(|d| Some(&d.id) == id)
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
    fn save_subject_changed(&self, force_name: bool) {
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

    fn save_pick(&self, what: i32) {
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

    fn clear_save_errors(&self) {
        self.with_presets(|m| {
            m.set_save_name_error(SharedString::new());
            m.set_save_author_error(SharedString::new());
            m.set_save_desc_error(SharedString::new());
            m.set_save_tags_error(SharedString::new());
            m.set_save_error(SharedString::new());
        });
    }

    /// A field changed: the counter is current and the old errors are gone.
    fn save_edited(&self) {
        self.clear_save_errors();
        self.with_presets(|m| {
            let n = m.get_save_desc().chars().count();
            m.set_save_desc_count(format!("{n} of {MAX_DESCRIPTION_CHARS}").into());
        });
    }

    fn save_tags_written(&self) {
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
    fn save_tag_edited(&self, text: &str) {
        if let Some(done) = text.strip_suffix([',', ' ']) {
            return self.save_tag_add(done);
        }
        let typed = presets::tag_typing(text);
        if typed != text {
            self.with_presets(|m| m.set_save_tag_text(typed.as_str().into()));
        }
    }

    fn save_tag_add(&self, text: &str) {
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
    fn save_tag_remove(&self, index: i32) {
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
    fn save_built(&self) -> Option<Preset> {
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

    fn save_commit(&self) {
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

    fn save_export(&self) {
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

    fn close_save(&self) {
        self.state.borrow_mut().presets.save = None;
        self.with_presets(|m| {
            m.set_save_open(false);
            m.set_save_layer_only(false);
        });
    }

    fn save_share_help(&self) {
        let url = format!("{REPO_URL}/blob/main/presets/README.md");
        if let Err(e) = self.host.open_url(&url) {
            self.show_error(&format!("Couldn't open the link: {e}"));
        }
    }

    // ---- Wiring ----

    fn wire_presets(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let model = window.global::<PresetsModel>();
        let app = self
            .me
            .upgrade()
            .expect("the app outlives its window callbacks");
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
        on!(on_online_refresh, |a| a.online_refresh());
        on!(on_filters_changed, |a| a.filters_changed());
        on!(on_clear_filters, |a| a.clear_filters());
        on!(on_import_file, |a| a.import_file());
        on!(on_select, |a, key| a.select_preset(&key));
        on!(on_preview_resized, |a| a.sync_presets_ui());
        on!(on_toggle_paused, |a| a.toggle_paused());
        on!(on_add, |a| a.add_selected());
        on!(on_try_on, |a| a.try_selected());
        on!(on_export_file, |a| a.export_selected());
        on!(on_delete_selected, |a| a.delete_selected());
        on!(on_tag_clicked, |a, tag| a.tag_clicked(&tag));
        on!(on_review, |a| a.review_selected());
        on!(on_try_keep, |a| a.try_keep());
        on!(on_try_stop, |a| a.stop_try());
        on!(on_gallery_pick, |a, key| a.gallery_pick(&key));
        on!(on_browse_effects, |a| a.browse_effects());
        on!(on_open_save, |a, what| a.open_save(what));
        on!(on_save_pick, |a, what| a.save_pick(what));
        on!(on_save_edited, |a| a.save_edited());
        on!(on_save_tag_edited, |a, text| a.save_tag_edited(&text));
        on!(on_save_tag_add, |a, text| a.save_tag_add(&text));
        on!(on_save_tag_remove, |a, i| a.save_tag_remove(i));
        on!(on_save_commit, |a| a.save_commit());
        on!(on_save_export, |a| a.save_export());
        on!(on_save_cancel, |a| a.close_save());
        on!(on_save_share_help, |a| a.save_share_help());
    }

    /// For tests: the names the Presets view lists, in order.
    #[doc(hidden)]
    pub fn preset_row_names(&self) -> Vec<String> {
        self.preset_models
            .rows
            .iter()
            .map(|r| r.name.to_string())
            .collect()
    }

    /// For tests: how many times the inspector's Preset menu built its lists.
    #[doc(hidden)]
    pub fn layer_menu_builds(&self) -> usize {
        self.state.borrow().presets.layer_menu.builds
    }
}

#[cfg(test)]
mod tests {
    use led_core::{EffectSpec, Rgb, preset::Meta};

    use super::*;
    use crate::sample;

    fn entries(n: usize) -> Vec<Entry> {
        (0..n)
            .map(|i| {
                let layer = Layer::new(EffectSpec::solid(Rgb::new((i % 256) as u8, 7, 9)));
                let preset =
                    Preset::from_layer(&layer, format!("Preset {i}"), Meta::default(), None);
                Entry {
                    key: format!("yours/{i}.json"),
                    source: Source::Yours,
                    file: None,
                    title: preset.name.clone(),
                    item: Ok(preset),
                    online: None,
                }
            })
            .collect()
    }

    #[test]
    fn a_second_pass_over_the_same_rows_draws_nothing_and_changes_no_row() {
        let layout = sample::ansi_60(false);
        let list = entries(500);
        let mut art = RowArt::default();
        let pass = |art: &mut RowArt, layout: &Layout| {
            art.for_layout(Some(layout));
            rows_of(
                [&list, &[], &[]],
                |_| true,
                Some(layout),
                None,
                "Online",
                art,
            )
            .0
        };
        let first = pass(&mut art, &layout);
        assert_eq!((first.len(), art.draws), (500, 500));
        let second = pass(&mut art, &layout);
        assert_eq!(art.draws, 500, "every picture came from the cache");
        assert!(
            first == second,
            "equal rows: the model has nothing to write"
        );

        // Another keyboard needs other pictures; Yours read again forgets only its own.
        let iso = sample::ansi_60(true);
        pass(&mut art, &iso);
        assert_eq!(art.draws, 1_000);
        art.forget_yours();
        pass(&mut art, &iso);
        assert_eq!(art.draws, 1_500);
    }

    fn named(source: Source, key: &str, name: &str, layer: &Layer) -> Entry {
        let preset = Preset::from_layer(layer, name, Meta::default(), None);
        Entry {
            key: key.into(),
            source,
            file: None,
            title: name.into(),
            item: Ok(preset),
            online: None,
        }
    }

    #[test]
    fn the_gallery_tab_lists_every_effect_preset_by_effect_yours_first() {
        let layout = sample::ansi_60(false);
        let wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        let ripple = Layer::new(EffectSpec::default_for(EffectKind::Ripple));
        let yours = [
            named(Source::Yours, "yours/b.json", "beta", &wave),
            named(Source::Yours, "yours/a.json", "Alpha", &ripple),
            named(Source::Yours, "yours/w.json", "Zulu", &wave),
        ];
        let downloaded = [named(Source::Online, "online/d", "Delta", &wave)];
        let built = crate::presets::builtin();
        let mut art = RowArt::default();
        art.for_layout(Some(&layout));
        let rows = gallery_rows(&built, &yours, &downloaded, Some(&layout), &mut art);
        let headings: Vec<(usize, &str)> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.heading.is_empty())
            .map(|(i, r)| (i, r.heading.as_str()))
            .collect();
        // The order of `EffectKind::ALL`; Wave: 8 built-in + 3 of the person's; Ripple: 4 + 1.
        assert_eq!(
            headings.iter().map(|h| h.1).collect::<Vec<_>>(),
            [
                "STATIC COLOR  6",
                "PER-KEY PAINT  1",
                "BREATHING  4",
                "WAVE  11",
                "SPECTRUM CYCLE  4",
                "REACTIVE RIPPLE  5",
                "REACTIVE KEY FADE  4"
            ]
        );
        assert_eq!(rows.len(), 35);
        let wave_at = headings[3].0;
        let wave_names: Vec<&str> = rows[wave_at..wave_at + 11]
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(&wave_names[..4], ["beta", "Zulu", "Delta", "Aurora wave"]);
        assert!(rows[wave_at..wave_at + 2].iter().all(|r| r.yours) && !rows[wave_at + 2].yours);
        assert_eq!(rows[wave_at].sub, "6 colors · 1.0×");
        assert_eq!(
            rows[headings[5].0].name, "Alpha",
            "Yours before the built-in ones"
        );
        assert!(rows.iter().all(|r| r.warn.is_empty()));
        // A second pass draws nothing: the 56 x 24 pictures are cached apart from the lists' bigger ones.
        let draws = art.draws;
        gallery_rows(&built, &yours, &downloaded, Some(&layout), &mut art);
        assert_eq!(art.draws, draws);
    }
}
