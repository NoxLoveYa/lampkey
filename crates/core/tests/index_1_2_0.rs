//! Lampkey 1.2.0 downloads the same `presets/index.json` as this build. This reads an index of today the way the
//! tag `v1.2.0` does (`crates/core/src/preset_index.rs`, `Index::parse_counting`): the fields of its entry and its
//! steps are copied here as they were, and must not follow later changes.

use led_core::{
    Rgb,
    index_file::schema_of,
    key::KeyId,
    preset::{Kind, ONLINE_PRESET_LIMIT, Preset, PresetId, builtin, builtin_added},
    preset_index::{INDEX_LIMIT, Index, IndexEntry},
};
use serde::Deserialize;

/// `IndexEntry` of 1.0.0 to 1.2.0.
#[derive(Deserialize)]
#[allow(dead_code)]
struct EntryOf120 {
    id: PresetId,
    kind: Kind,
    name: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    layers: Option<usize>,
    #[serde(default)]
    effect: Option<String>,
    #[serde(default)]
    layout: Option<String>,
    #[serde(default)]
    keys: Vec<KeyId>,
    schema: u32,
    #[serde(default)]
    app: Option<String>,
    size: usize,
    sha256: String,
    colors: Vec<Rgb>,
    frame: String,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct IndexOf120 {
    schema: u32,
    generated: String,
    commit: String,
    presets: Vec<serde_json::Value>,
}

#[test]
fn lampkey_1_2_0_reads_an_index_with_the_new_fields() {
    let entries: Vec<IndexEntry> = builtin()
        .into_iter()
        .map(|(id, json)| {
            let preset = Preset::parse(json, ONLINE_PRESET_LIMIT).unwrap();
            let frame = [Rgb::WHITE; 105];
            let added = builtin_added(&id.to_string()).map(str::to_owned);
            let mut entry = IndexEntry::new(id, &preset, json.as_bytes(), &frame).unwrap();
            entry.added = added;
            entry
        })
        .collect();
    let index = Index::new(
        "2026-12-30T10:00:00Z".into(),
        "a".repeat(40),
        entries.clone(),
    );
    let json = index.to_json().unwrap();
    assert!(json.contains("\"added\":\"") && json.contains("\"motion\":\""));

    // 1.2.0: the size first, then the schema, the header, and every entry alone.
    assert!(json.len() <= INDEX_LIMIT);
    assert_eq!(schema_of(&json).unwrap(), 1);
    let read: IndexOf120 = serde_json::from_str(&json).unwrap();
    let old: Vec<EntryOf120> = read
        .presets
        .into_iter()
        .map(|v| serde_json::from_value(v).expect("1.2.0 reads the entry"))
        .collect();
    assert_eq!(old.len(), entries.len());
    for (old, new) in old.iter().zip(&index.presets) {
        assert_eq!((&old.id, &old.name), (&new.id, &new.name));
        assert_eq!((old.size, &old.sha256), (new.size, &new.sha256));
        assert_eq!(old.frame, new.frame);
    }
}
