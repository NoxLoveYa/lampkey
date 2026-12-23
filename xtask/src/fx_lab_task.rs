//! `cargo xtask fx-lab`: writes `mockup/fx-lab/index.html`, the page on which the presets of `presets/` that
//! have a scene are watched and judged. One file with everything inside (the effects as WebAssembly, the boards,
//! the presets), so it opens from disk and asks the network for nothing. Never committed.

use std::{collections::HashSet, error::Error, fs, path::Path};

use led_core::{
    EffectKind, EffectSpec, Layer, Scene,
    effect::Role,
    preset::{ONLINE_PRESET_LIMIT, Preset},
};
use serde_json::{Value, json};

use crate::site_task::{build_wasm, check_target, root};

type Res<T> = Result<T, Box<dyn Error>>;

/// The boards of the page's switch, the default first.
const BOARDS: [&str; 3] = ["60he-plus-ansi", "80he-ansi", "two-he-ansi"];
/// In the order they are put in the page: each uses the ones before it.
const SCRIPTS: [&str; 5] = ["engine.js", "board.js", "typist.js", "layers.js", "lab.js"];

pub fn run() -> Res<()> {
    let root = root();
    check_target()?;
    let wasm = fs::read(build_wasm(&root)?)?;
    let data = json!({
        "wasm": base64(&wasm),
        "boards": boards(&root)?,
        "scenes": scenes(),
        "presets": all_presets(&root)?,
    });
    let dir = root.join("mockup").join("fx-lab");
    let source = |name: &str| {
        let path = dir.join("src").join(name);
        fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    };
    let script = SCRIPTS
        .iter()
        .map(|name| source(name))
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    let page = assemble(&source("page.html")?, &source("style.css")?, &data, &script)?;
    let out = dir.join("index.html");
    fs::write(&out, page)?;
    println!("{}", std::path::absolute(&out)?.display());
    println!(
        "{} presets; effects wasm is {} bytes, the page {} bytes",
        data["presets"].as_array().map_or(0, Vec::len),
        wasm.len(),
        fs::metadata(&out)?.len()
    );
    Ok(())
}

/// The page with its three marks filled in.
fn assemble(page: &str, style: &str, data: &Value, script: &str) -> Res<String> {
    // `<` only occurs inside JSON strings, where `\u003c` means the same: no text can close the tag.
    let data = data.to_string().replace('<', "\\u003c");
    let parts = [
        ("/*style*/", style),
        ("/*data*/", data.as_str()),
        ("/*script*/", script),
    ];
    // Cut at the marks first, so a mark inside an inserted text stays as it is.
    let mut rest = page;
    let mut out = String::new();
    for (mark, text) in parts {
        let (before, after) = rest
            .split_once(mark)
            .ok_or_else(|| format!("page.html lacks {mark}, or has it out of order"))?;
        out.push_str(before);
        out.push_str(text);
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

fn boards(root: &Path) -> Res<Vec<Value>> {
    let dir = root.join("crates/provider-wooting/layouts/wooting");
    BOARDS
        .iter()
        .map(|id| {
            let path = dir.join(format!("{id}.json"));
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let name = serde_json::from_str::<Value>(&text)?["name"].clone();
            Ok(json!({ "id": id, "name": name, "text": text }))
        })
        .collect()
}

fn scenes() -> Vec<Value> {
    Scene::ALL
        .iter()
        .map(|&s| json!({ "id": s, "label": s.label() }))
        .collect()
}

/// The presets with a scene: the effect ones, then the looks.
fn all_presets(root: &Path) -> Res<Vec<Value>> {
    let dir = root.join("presets");
    let mut all = presets(&dir, "effect")?;
    all.extend(presets(&dir, "profile")?);
    all.retain(|p| !p["scene"].is_null());
    Ok(all)
}

/// Every `.json` of `dir/folder`, sorted by file name, checked with the app's own parser. `file` is the preset's
/// id, which its verdict is kept under; `own` says that no layer draws another scene than `scene`.
fn presets(dir: &Path, folder: &str) -> Res<Vec<Value>> {
    let dir = dir.join(folder);
    let mut files = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    files.retain(|p| p.extension().is_some_and(|x| x == "json"));
    files.sort();
    files
        .iter()
        .map(|path| {
            let at = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
            let text = fs::read_to_string(path).map_err(|e| at(&e))?;
            let preset = Preset::parse(&text, ONLINE_PRESET_LIMIT).map_err(|e| at(&e))?;
            let mut scenes = preset.layers.iter().filter_map(|l| match l.effect {
                EffectSpec::Scene { scene, .. } => Some(scene),
                _ => None,
            });
            let scene = scenes.next();
            let own = scenes.all(|s| Some(s) == scene);
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            Ok(json!({
                "file": format!("{folder}/{stem}"),
                "name": preset.name,
                "description": preset.meta.description,
                "scene": scene,
                "own": own,
                "layers": layers(&preset.layers),
                "text": text,
            }))
        })
        .collect()
}

/// What each layer does in its pile, the top one first as in the file. Only the lowest is the base: an
/// effect of that role lying higher adds its movement, or its colour when it is still, as the app words it.
pub(crate) fn roles(layers: &[Layer]) -> Vec<&'static str> {
    let lowest = layers.len().saturating_sub(1);
    layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let kind = layer.effect.kind();
            match kind.role() {
                Role::Base if i == lowest => "base",
                Role::Base if kind == EffectKind::Static => "colour",
                Role::Base | Role::Animated => "animated",
                Role::Reactive => "reactive",
                Role::Painted => "painted",
            }
        })
        .collect()
}

/// What the page says about each layer, the top one first.
fn layers(layers: &[Layer]) -> Vec<Value> {
    layers
        .iter()
        .zip(roles(layers))
        .map(|(layer, role)| {
            let kind = layer.effect.kind();
            let mut colors = match &layer.effect {
                EffectSpec::Paint { keys } => keys.values().copied().collect(),
                effect => effect.colors().unwrap_or_default().to_vec(),
            };
            let mut seen = HashSet::new();
            colors.retain(|c| seen.insert(*c));
            json!({
                "label": kind.label(),
                "role": role,
                "colors": colors,
                "brightness": layer.brightness,
                "mix": layer.blend,
            })
        })
        .collect()
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_like_the_standard() {
        for (text, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(text.as_bytes()), encoded);
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xbf]), "+/+/");
    }

    #[test]
    fn the_page_keeps_inserted_text_as_it_is() {
        let data = json!({ "a": "</script>/*script*/" });
        let page = assemble(
            "<s>/*style*/</s><d>/*data*/</d><j>/*script*/</j>",
            "/*data*/",
            &data,
            "go()",
        )
        .unwrap();
        assert_eq!(
            page,
            "<s>/*data*/</s><d>{\"a\":\"\\u003c/script>/*script*/\"}</d><j>go()</j>"
        );
        assert!(assemble("/*data*//*style*//*script*/", "", &data, "").is_err());
    }

    #[test]
    fn the_presets_and_boards_load() {
        let root = root();
        assert_eq!(boards(&root).unwrap().len(), BOARDS.len());
        let presets = all_presets(&root).unwrap();
        for folder in ["effect/", "profile/"] {
            assert!(
                presets
                    .iter()
                    .any(|p| p["file"].as_str().unwrap().starts_with(folder))
            );
        }
        for scene in Scene::ALL {
            assert!(
                presets
                    .iter()
                    .any(|p| p["own"] == true && p["scene"] == json!(scene)),
                "{scene:?}"
            );
        }
        for preset in &presets {
            let layers = preset["layers"].as_array().unwrap();
            let bases = layers.iter().filter(|l| l["role"] == "base").count();
            assert_eq!(bases, 1, "{}", preset["file"]);
            assert_eq!(layers.last().unwrap()["role"], "base", "{}", preset["file"]);
        }
    }

    #[test]
    fn only_the_lowest_layer_is_the_base() {
        let of = |kinds: &[EffectKind]| {
            let pile: Vec<_> = kinds
                .iter()
                .map(|&k| Layer::new(EffectSpec::default_for(k)))
                .collect();
            layers(&pile)
                .iter()
                .map(|l| l["role"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        use EffectKind::*;
        assert_eq!(
            of(&[
                Paint,
                Ripple,
                Scene(led_core::Scene::Fireflies),
                Wave,
                Static,
                Static
            ]),
            [
                "painted", "reactive", "animated", "animated", "colour", "base"
            ]
        );
        assert_eq!(of(&[Wave]), ["base"]);
    }
}
