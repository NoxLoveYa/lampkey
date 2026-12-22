//! The list of the presets: its rows, its filters and what the gallery's Presets tab lists.

use std::collections::HashMap;

use led_core::{
    EffectKind, Layer, Layout,
    preset::{Kind, Preset},
};
use slint::{Image, Model as _, SharedString};

use super::{
    super::{App, State, anim::with_layout, online},
    Models,
    detail::{Detail, PreviewSpec, detail_of},
    on_keyboard,
};
use crate::{
    PresetRow, Screen,
    online::entries as online_entries,
    presets::{self, Entry, Fetch, Filter, Source},
    reference_layout, thumbs,
};

/// A picture in a row of the Presets view.
pub(super) const LIST_SIZE: (u32, u32) = (152, 68);
/// A picture in a row of the gallery's Presets tab (`docs/LIGHTING.md` §3.6).
pub const GALLERY_ROW_SIZE: (u32, u32) = (56, 24);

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
pub(super) const ART_LIMIT: usize = 4096;

impl RowArt {
    /// The layout shown changed: what was drawn for the old one is of no use.
    pub(super) fn for_layout(&mut self, layout: Option<&Layout>) {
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
    pub(super) fn of(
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

/// The row with `key` shows `pct` percent of a download: the bar moves, nothing else is built again.
pub(in crate::app) fn sync_row(models: &Models, key: &str, pct: i32) {
    for (i, mut row) in models.rows.iter().enumerate() {
        if row.key == key {
            row.progress = pct;
            models.rows.set_row_data(i, row);
            return;
        }
    }
}

pub(super) fn row(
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
pub(super) fn frame_of(
    index: &led_core::preset_index::IndexEntry,
) -> Option<(Layout, Vec<led_core::Rgb>)> {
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
pub(super) fn rows_of<'a>(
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
pub(super) fn gallery_rows(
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

/// Everything the Presets view and the gallery tab show.
pub(super) struct View {
    rows: Vec<PresetRow>,
    gallery: Vec<PresetRow>,
    tag_options: Vec<String>,
    tag: i32,
    fit_label: String,
    fit_enabled: bool,
    empty: String,
    filtered: bool,
    detail: Option<Detail>,
    online: online::OnlineView,
    /// "ONLINE  0" over the note of an Online group that has no rows.
    online_heading: String,
}

pub(super) fn build_view(s: &mut State, preview: PreviewSpec, now: Option<u64>) -> View {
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
        online,
        online_heading,
    }
}

impl App {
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
        super::super::sync_model(&self.preset_models.rows, view.rows);
        super::super::sync_model(&self.preset_models.gallery, view.gallery);
        super::super::sync_model(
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

    pub(super) fn filters_changed(&self) {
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

    pub(super) fn clear_filters(&self) {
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
    pub(super) fn browse_effects(&self) {
        self.clear_filters();
        self.state.borrow_mut().presets.filter.kind = Some(Kind::Effect);
        self.with_presets(|m| m.set_kind(2));
        self.sync_presets_ui();
        self.go(Screen::Presets);
    }

    pub(super) fn tag_clicked(&self, tag: &str) {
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

    pub(super) fn select_preset(&self, key: &str) {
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
