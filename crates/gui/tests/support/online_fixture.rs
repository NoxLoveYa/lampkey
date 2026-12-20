//! A fake GitHub for the online presets: a transport that serves a published index and its files from memory, and
//! three small presets to publish. Shared by the unit tests of `gui::online` and the Presets section of `shots.rs`
//! (`#[path]`), so it uses nothing of `gui` itself. Nothing here touches the network.
#![allow(dead_code)]

use std::{
    collections::HashMap,
    io::Cursor,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use catalog::{FetchError, Response, Transport};
use led_core::{
    Rgb,
    preset::{Preset, PresetId},
    preset_index::{Index, IndexEntry, sha256_hex},
};

pub const INDEX_URL: &str = "https://fixture.test/main/presets/index.json";
pub const FILES_URL: &str = "https://fixture.test/files";
pub const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
pub const WHEN: &str = "2026-12-20T10:12:00Z";

/// A profile of two layers, no keys.
pub const SUNRISE: (&str, &str) = (
    "profile/sunrise",
    r##"{ "schema": 2, "kind": "profile", "name": "Sunrise",
  "meta": { "author": "kiko", "description": "Warm light over a calm base.", "tags": ["calm", "warm"], "app": "0.1.0" },
  "brightness": 1.0,
  "layers": [
    { "name": "Glow", "effect": { "type": "wave", "speed": 0.5, "direction": "right", "colors": ["#ff9a3d", "#ff3b6a"] } },
    { "name": "Base", "effect": { "type": "static", "colors": ["#1a1030"] } } ] }"##,
);

/// An effect painting three keys, two of them on the numpad: a 60 % keyboard lacks them.
pub const NUMPAD_GLOW: (&str, &str) = (
    "effect/numpad-glow",
    r##"{ "schema": 2, "kind": "effect", "name": "Numpad glow",
  "meta": { "author": "kiko", "tags": ["gaming"], "app": "0.1.0" },
  "layout": { "id": "wooting/two-he-iso", "name": "Wooting Two HE (ISO)" },
  "brightness": 1.0,
  "layers": [ { "effect": { "type": "paint", "keys": {
      "Numpad1": "#35c4f0", "Numpad2": "#35c4f0", "KeyW": "#ffffff" } } } ] }"##,
);

/// An effect with no keys.
pub const TIDE: (&str, &str) = (
    "effect/tide",
    r##"{ "schema": 2, "kind": "effect", "name": "Tide",
  "meta": { "author": "kiko", "tags": ["calm"], "app": "0.1.0" },
  "brightness": 1.0,
  "layers": [ { "effect": { "type": "wave", "speed": 0.8, "direction": "left", "colors": ["#2f6bff", "#1de9b6"] } } ] }"##,
);

/// A second effect with no keys: a row that is not downloaded while the others are.
pub const TWILIGHT: (&str, &str) = (
    "effect/twilight",
    r##"{ "schema": 2, "kind": "effect", "name": "Twilight",
  "meta": { "author": "kiko", "tags": ["warm"], "app": "0.1.0" },
  "brightness": 1.0,
  "layers": [ { "effect": { "type": "breathing", "speed": 0.4, "colors": ["#ff7a45", "#7a3dff"] } } ] }"##,
);

/// A third effect with no keys.
pub const DAWN: (&str, &str) = (
    "effect/dawn",
    r##"{ "schema": 2, "kind": "effect", "name": "Dawn",
  "meta": { "author": "kiko", "tags": ["calm"], "app": "0.1.0" },
  "brightness": 1.0,
  "layers": [ { "effect": { "type": "static", "colors": ["#ffd9a0"] } } ] }"##,
);

pub fn reference_keys() -> usize {
    provider_wooting::models::load_layout("wooting/two-he-iso")
        .expect("the reference layout is embedded")
        .keys
        .len()
}

/// The entry of one file, with a frame that fits the reference layout.
pub fn entry(id: &str, json: &str) -> IndexEntry {
    let preset = Preset::parse(json, 64 * 1024).expect("the fixture is a valid preset");
    let frame: Vec<Rgb> = (0..reference_keys())
        .map(|i| Rgb::new((i % 256) as u8, 60, 200))
        .collect();
    IndexEntry::new(
        id.parse::<PresetId>().expect("a valid id"),
        &preset,
        json.as_bytes(),
        &frame,
    )
    .expect("the fixture entry is valid")
}

/// What the repository publishes: the index and the file of each entry by id.
pub struct Published {
    pub index: Index,
    pub files: HashMap<String, Vec<u8>>,
}

pub fn publish(presets: &[(&str, &str)]) -> Published {
    let entries = presets.iter().map(|(id, json)| entry(id, json)).collect();
    Published {
        index: Index::new(WHEN.into(), COMMIT.into(), entries),
        files: presets
            .iter()
            .map(|(id, json)| ((*id).to_owned(), json.as_bytes().to_vec()))
            .collect(),
    }
}

pub fn file_url(id: &str) -> String {
    format!("{FILES_URL}/{COMMIT}/presets/{id}.json")
}

#[derive(Default)]
pub struct FakeNet {
    /// `None` answers 404.
    routes: Mutex<HashMap<String, Option<Vec<u8>>>>,
    /// Every request fails as if there were no connection.
    pub offline: AtomicBool,
    gets: Mutex<Vec<String>>,
}

impl FakeNet {
    pub fn serve(&self, url: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(url.into(), Some(body));
    }

    pub fn missing(&self, url: &str) {
        self.routes.lock().unwrap().insert(url.into(), None);
    }

    /// The index and every file of `published`.
    pub fn put(&self, published: &Published) {
        self.serve(INDEX_URL, published.index.to_json().unwrap().into_bytes());
        for (id, bytes) in &published.files {
            self.serve(&file_url(id), bytes.clone());
        }
    }

    pub fn set_offline(&self, on: bool) {
        self.offline.store(on, Ordering::Relaxed);
    }

    /// How many times `url` was asked for.
    pub fn count(&self, url: &str) -> usize {
        self.gets
            .lock()
            .unwrap()
            .iter()
            .filter(|u| *u == url)
            .count()
    }

    pub fn total(&self) -> usize {
        self.gets.lock().unwrap().len()
    }
}

impl Transport for FakeNet {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        self.gets.lock().unwrap().push(url.to_owned());
        if self.offline.load(Ordering::Relaxed) {
            return Err(FetchError::Network("no connection".into()));
        }
        match self.routes.lock().unwrap().get(url) {
            Some(Some(body)) => Ok(Response {
                content_length: Some(body.len() as u64),
                body: Box::new(Cursor::new(body.clone())),
            }),
            _ => Err(FetchError::NotFound),
        }
    }
}

/// `bytes` and the entry that matches them: the file is as the index says, whatever the file says of itself.
pub fn forge(entry: &mut IndexEntry, bytes: &[u8]) {
    entry.size = bytes.len();
    entry.sha256 = sha256_hex(bytes);
}
