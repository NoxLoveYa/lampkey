//! The Presets tab of the old effect gallery: every local effect preset in rows, grouped by effect.
// shortcut: goes with `ui/gallery.slint` once the effect picker replaces it.

use std::collections::HashMap;

use led_core::{EffectKind, Layer, Layout, preset::Kind};
use slint::Image;

use super::{super::anim::with_layout, on_keyboard};
use crate::{
    PresetRow,
    presets::{self, Entry, Source},
    thumbs,
};

/// A picture in a row (`docs/LIGHTING.md` §3.6).
pub const GALLERY_ROW_SIZE: (u32, u32) = (56, 24);

/// The pictures of the rows, kept so that a second pass does not draw them again. Slint compares images by pointer: a
/// row built from a kept picture is equal to the one it replaces, so `sync_model` leaves it alone.
#[derive(Default)]
pub(crate) struct RowArt {
    /// The id of the layout the pictures were drawn for; another one empties the cache.
    layout: Option<String>,
    rows: HashMap<String, Image>,
    /// Pictures drawn so far, for the tests.
    pub(crate) draws: usize,
}

impl RowArt {
    pub(super) fn for_layout(&mut self, layout: Option<&Layout>) {
        let id = layout.map(|l| l.id.clone());
        if self.layout != id {
            self.layout = id;
            self.rows.clear();
        }
    }

    /// Files were read again: they may have other content under the same name.
    pub(super) fn forget(&mut self, source: &str) {
        self.rows.retain(|key, _| !key.starts_with(source));
    }

    fn of(&mut self, key: &str, layers: &[Layer], layout: Option<&Layout>) -> Image {
        if let Some(kept) = self.rows.get(key) {
            return kept.clone();
        }
        let picture = with_layout(layout, |l| {
            let (w, h) = GALLERY_ROW_SIZE;
            thumbs::draw(l, &thumbs::still(l, layers), w, h)
        });
        self.draws += 1;
        self.rows.insert(key.to_owned(), picture.clone());
        picture
    }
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
                let placed = entry.preset().map(|p| on_keyboard(p, layout).layers);
                rows.push(PresetRow {
                    yours: entry.source == Source::Yours,
                    key: entry.key.as_str().into(),
                    name: entry.title.as_str().into(),
                    // "3 colors · 1.2×"
                    sub: presets::row_facts(layer).into(),
                    thumb: art.of(&entry.key, &placed.unwrap_or_default(), layout),
                    ..PresetRow::default()
                });
            }
        }
        let count = rows.len() - first;
        if let Some(r) = rows.get_mut(first) {
            r.heading = format!("{}  {count}", kind.label().to_uppercase()).into();
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use led_core::{
        EffectSpec,
        preset::{Meta, Preset},
    };

    use super::*;
    use crate::sample;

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
        // A second pass draws nothing and changes no row, so the model has nothing to write.
        assert_eq!(art.draws, 35);
        let again = gallery_rows(&built, &yours, &downloaded, Some(&layout), &mut art);
        assert!(art.draws == 35 && again == rows);
        // Yours read again forgets only its own; another keyboard needs other pictures.
        art.forget("yours/");
        gallery_rows(&built, &yours, &downloaded, Some(&layout), &mut art);
        assert_eq!(art.draws, 38);
        art.for_layout(Some(&sample::ansi_60(true)));
        gallery_rows(
            &built,
            &yours,
            &downloaded,
            Some(&sample::ansi_60(true)),
            &mut art,
        );
        assert_eq!(art.draws, 73);
    }
}
