//! The Online group of the Presets screen: one entry per line of the index, with what is known of its file. A preset
//! that is not downloaded is shown from the index alone (name, sentences, thumbnail from `frame`).

use std::collections::{HashMap, HashSet};

use led_core::{
    EffectSpec, Layer, Rgb,
    preset::{LayoutRef, Meta, Preset, PresetId},
    preset_index::{Index, IndexEntry},
};

use crate::presets::{Entry, Fetch, Remote, Source, Unreadable};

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
