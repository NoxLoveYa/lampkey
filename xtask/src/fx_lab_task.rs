//! `cargo xtask fx-lab`: writes `mockup/fx-lab/index.html`, the page on which the candidate presets of
//! `presets/lab/` are watched and judged. One file with everything inside (the effects as WebAssembly, the
//! boards, the presets), so it opens from disk and asks the network for nothing. Never committed.

use std::{error::Error, fs, path::Path};

use led_core::{
    EffectSpec, Scene,
    preset::{ONLINE_PRESET_LIMIT, Preset},
};
use serde_json::{Value, json};

use crate::site_task::{build_wasm, check_target, root};

type Res<T> = Result<T, Box<dyn Error>>;

/// The boards of the page's switch, the default first.
const BOARDS: [&str; 3] = ["60he-plus-ansi", "80he-ansi", "two-he-ansi"];
/// In the order they are put in the page: each uses the ones before it.
const SCRIPTS: [&str; 4] = ["engine.js", "board.js", "typist.js", "lab.js"];

pub fn run() -> Res<()> {
    let root = root();
    check_target()?;
    let wasm = fs::read(build_wasm(&root)?)?;
    let data = json!({
        "wasm": base64(&wasm),
        "boards": boards(&root)?,
        "scenes": scenes(),
        "presets": presets(&root.join("presets").join("lab"))?,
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
        .map(|&s| json!({ "id": s, "label": s.label(), "reactive": s.needs_input() }))
        .collect()
}

/// Every `.json` of `dir`, sorted by file name, checked with the app's own parser.
fn presets(dir: &Path) -> Res<Vec<Value>> {
    let mut files = fs::read_dir(dir)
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
            let scene = preset
                .layers
                .iter()
                .find_map(|l| match l.effect {
                    EffectSpec::Scene { scene, .. } => Some(scene),
                    _ => None,
                })
                .ok_or_else(|| at(&"no scene layer"))?;
            let file = path.file_stem().map(|s| s.to_string_lossy().into_owned());
            Ok(json!({
                "file": file,
                "name": preset.name,
                "description": preset.meta.description,
                "scene": scene,
                "text": text,
            }))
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
    fn the_lab_presets_and_boards_load() {
        let root = root();
        assert_eq!(boards(&root).unwrap().len(), BOARDS.len());
        let presets = presets(&root.join("presets").join("lab")).unwrap();
        assert!(!presets.is_empty());
    }
}
