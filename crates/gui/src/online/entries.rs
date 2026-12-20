//! The Online group of the Presets view: one entry per line of the index, with what is known of its file. A preset
//! that is not downloaded is shown from the index alone (name, sentences, thumbnail from `frame`).

use std::collections::{HashMap, HashSet};

use led_core::{
    EffectSpec, Layer, Rgb,
    preset::{Kind, LayoutRef, Meta, Preset, PresetId, effect_kind_of_type},
    preset_index::{Index, IndexEntry},
};

use crate::presets::{Entry, Fetch, Remote, Source, Unreadable, count};

use super::job::Failure;

/// The entries of `index`, without the built-ins. A preset in `loaded` is `Ready`; else its state is in `fetch`;
/// else it is `Cached` when its file is in `stored`.
pub fn entries(
    index: &Index,
    hide: &[PresetId],
    stored: &HashSet<String>,
    fetch: &HashMap<PresetId, Fetch>,
    loaded: &HashMap<PresetId, Preset>,
) -> Vec<Entry> {
    index
        .presets
        .iter()
        .filter(|e| !hide.contains(&e.id))
        .map(|e| {
            let key = format!("online/{}", e.id);
            let (item, state) = match loaded.get(&e.id) {
                Some(p) => (Ok(p.clone()), Fetch::Ready),
                None => {
                    let state = match fetch.get(&e.id) {
                        Some(f) => f.clone(),
                        None if stored.contains(&e.sha256) => Fetch::Cached,
                        None => Fetch::Idle,
                    };
                    let why = match &state {
                        Fetch::Failed(f) => f.text(),
                        _ => "Not downloaded yet".to_owned(),
                    };
                    let newer =
                        e.needs_newer_app() || matches!(&state, Fetch::Failed(Failure::Newer(_)));
                    (Err(Unreadable { why, newer }), state)
                }
            };
            Entry {
                key,
                source: Source::Online,
                file: None,
                title: e.name.clone(),
                item,
                online: Some(Remote {
                    index: e.clone(),
                    fetch: state,
                }),
            }
        })
        .collect()
}

/// A preset with the keys and the layout of the entry and nothing else: what "N keys to map" asks about.
pub fn keyed(entry: &IndexEntry) -> Preset {
    let keys = entry.keys.iter().map(|&k| (k, Rgb::WHITE)).collect();
    Preset {
        kind: entry.kind,
        name: entry.name.clone(),
        meta: Meta::default(),
        layout: entry.layout.clone().map(|id| LayoutRef { id, name: None }),
        fps: None,
        brightness: 1.0,
        layers: vec![Layer::new(EffectSpec::Paint { keys })],
    }
}

/// The effect's name for the row: "Ripple", or the type as written for one this build lacks.
fn effect_label(kind: &str) -> String {
    match effect_kind_of_type(kind) {
        Some(k) => k.label().to_owned(),
        None => {
            let mut chars = kind.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_uppercase()
                    .chain(chars.map(|c| if c == '_' { ' ' } else { c }))
                    .collect()
            })
        }
    }
}

fn what(entry: &IndexEntry) -> String {
    match (entry.kind, entry.layers, entry.effect.as_deref()) {
        (Kind::Effect, _, Some(kind)) => {
            let label = effect_label(kind);
            match entry.colors.len() {
                0 => label,
                n => format!("{label} · {}", count(n, "color", "colors")),
            }
        }
        (_, layers, _) => format!(
            "Profile · {}",
            count(layers.unwrap_or(1), "layer", "layers")
        ),
    }
}

/// The line under the name of a row: "Profile · 2 layers · by kiko".
pub fn sub_line(entry: &IndexEntry) -> String {
    match &entry.author {
        Some(author) => format!("{} · by {author}", what(entry)),
        None => what(entry),
    }
}

/// The line under the name in the detail card: "Profile · by kiko", "Effect · by june".
pub fn subline(entry: &IndexEntry) -> String {
    crate::presets::subline(entry.kind, entry.author.as_deref())
}

/// The detail card's first fact as far as the index tells: "Layers" with their count (the names are in the file),
/// or "Effect" with the type and its colors.
pub fn detail_facts(entry: &IndexEntry) -> (&'static str, String) {
    match (entry.kind, entry.layers, entry.effect.as_deref()) {
        (Kind::Effect, _, Some(_)) => ("Effect", what(entry)),
        (_, layers, _) => ("Layers", count(layers.unwrap_or(1), "layer", "layers")),
    }
}
