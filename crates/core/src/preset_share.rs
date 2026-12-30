//! Sharing a preset: the link that opens the GitHub form (`.github/ISSUE_TEMPLATE/share-preset.yml`) with the preset
//! in it, and what a shared preset may not claim. The bot behind the form is `cargo xtask share`.

use std::fmt::Write as _;

use serde::Serialize;

use crate::{
    effect::{BlendMode, EffectSpec, Layer},
    key::KeyId,
    preset::{Kind, LayoutRef, Meta, ONLINE_PRESET_LIMIT, Preset, PresetError},
    profile_file::schema_for,
};

/// The empty form; `title` and `preset` are added to it.
pub const SHARE_FORM_URL: &str =
    "https://github.com/NoxLoveYa/lampkey/issues/new?template=share-preset.yml";

/// A visitor who is not signed in is sent to this with the whole link encoded once more.
const LOGIN_URL: &str = "https://github.com/login?return_to=";

/// The longest [`LOGIN_URL`] link a filled form may turn into.
///
/// Measured on github.com on 2026-12-30, signed out: the login page answered at 6,997 bytes and gave a server error
/// at 7,079, and longer still the form was dropped without a word. Assumed: that GitHub keeps doing at least this,
/// and that a signed-in visitor, who is reported to get up to 8,191 bytes of the link itself, is never worse off.
pub const LOGIN_LINK_LIMIT: usize = 6800;

/// How to hand a preset to the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareLink {
    /// Open `url`: the form holds the preset.
    Filled { url: String },
    /// Too long for a link. Put `text` on the clipboard, open `url` (the empty form) and ask the person to paste
    /// into the field "Preset".
    Paste { url: String, text: String },
}

/// The link that shares `preset`, or why the bot would refuse it: it must pass [`Preset::validate_for_sharing`],
/// must not name Lampkey as its author and its file must fit [`ONLINE_PRESET_LIMIT`].
pub fn share_link(preset: &Preset) -> Result<ShareLink, PresetError> {
    preset.validate_for_sharing()?;
    if preset
        .meta
        .author
        .as_deref()
        .is_some_and(is_reserved_author)
    {
        return Err(PresetError::ReservedAuthor);
    }
    let size = preset.to_json()?.len() + 1;
    if size > ONLINE_PRESET_LIMIT {
        return Err(PresetError::TooLarge {
            size,
            limit: ONLINE_PRESET_LIMIT,
        });
    }
    let text = compact_json(preset)?;
    let title = encode(&format!("Preset: {}", preset.name));
    let empty = format!("{SHARE_FORM_URL}&title={title}");
    let filled = format!("{empty}&preset={}", encode(&text));
    Ok(if login_link_len(&filled) <= LOGIN_LINK_LIMIT {
        ShareLink::Filled { url: filled }
    } else {
        ShareLink::Paste { url: empty, text }
    })
}

/// True for "Lampkey" in any case, spacing or punctuation, and in the common lookalike letters. Only the presets
/// that come with the app carry that author.
pub fn is_reserved_author(author: &str) -> bool {
    let folded: String = author
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(fold)
        .collect();
    folded == "lampkey"
}

/// The same light on the keys: names, author and words do not make another preset of it. The bot refuses a second one.
pub fn same_look(a: &Preset, b: &Preset) -> bool {
    let unnamed = |layer: &Layer| Layer {
        name: String::new(),
        ..layer.clone()
    };
    a.brightness == b.brightness
        && a.layers.len() == b.layers.len()
        && a.layers
            .iter()
            .zip(&b.layers)
            .all(|(a, b)| unnamed(a) == unnamed(b))
}

/// The plain letter `c` looks like, `None` for what reads as a gap.
fn fold(c: char) -> Option<char> {
    // Full-width forms sit at a fixed distance from ASCII.
    let c = match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0)?,
        c => c,
    };
    Some(match c {
        'i' | '1' | '|' | 'і' | 'ι' | 'ӏ' => 'l',
        'а' | 'α' => 'a',
        'м' | 'ⅿ' => 'm',
        'р' | 'ρ' => 'p',
        'к' | 'κ' => 'k',
        'е' | 'ҽ' => 'e',
        'у' | 'γ' => 'y',
        // Blank or unseen, and not white space: soft hyphen, joiners, combining marks, fillers, blank braille.
        '\u{00AD}' | '\u{0300}'..='\u{036F}' | '\u{115F}' | '\u{1160}' | '\u{180E}' => return None,
        '\u{2060}'..='\u{2064}' | '\u{2800}' | '\u{3164}' | '\u{FFA0}' => return None,
        // Dashes and dots outside ASCII.
        '\u{2010}'..='\u{2015}' | '\u{00B7}' | '\u{2022}' => return None,
        c if c.is_whitespace() || c.is_ascii_punctuation() => return None,
        c => c,
    })
}

/// Percent-encoding of all but the unreserved characters of RFC 3986.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if unreserved(byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// The length of the sign-in link that carries `url`.
fn login_link_len(url: &str) -> usize {
    let escaped: usize = url.bytes().map(|b| if unreserved(b) { 1 } else { 3 }).sum();
    LOGIN_URL.len() + escaped
}

/// The preset file on one line, with every value a reader takes for granted left out.
fn compact_json(preset: &Preset) -> Result<String, PresetError> {
    #[derive(Serialize)]
    struct File<'a> {
        schema: u32,
        kind: Kind,
        name: &'a str,
        #[serde(skip_serializing_if = "is_empty")]
        meta: &'a Meta,
        #[serde(skip_serializing_if = "Option::is_none")]
        layout: Option<&'a LayoutRef>,
        #[serde(skip_serializing_if = "Option::is_none")]
        fps: Option<u8>,
        brightness: f32,
        layers: Vec<CompactLayer<'a>>,
    }
    #[derive(Serialize)]
    struct CompactLayer<'a> {
        #[serde(skip_serializing_if = "str::is_empty")]
        name: &'a str,
        effect: &'a EffectSpec,
        #[serde(skip_serializing_if = "Option::is_none")]
        opacity: Option<f32>,
        #[serde(skip_serializing_if = "BlendMode::is_default")]
        blend: BlendMode,
        #[serde(skip_serializing_if = "Option::is_none")]
        brightness: Option<f32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mask: Option<&'a std::collections::BTreeSet<KeyId>>,
    }
    fn is_empty(meta: &&Meta) -> bool {
        **meta == Meta::default()
    }
    let layers = preset
        .layers
        .iter()
        .map(|layer| {
            // Named one by one: a new field of `Layer` does not compile until it is written here.
            let Layer {
                name,
                effect,
                opacity,
                blend,
                brightness,
                enabled,
                mask,
            } = layer;
            CompactLayer {
                name,
                effect,
                opacity: (*opacity != 1.0).then_some(*opacity),
                blend: *blend,
                brightness: (*brightness != 1.0).then_some(*brightness),
                enabled: (!*enabled).then_some(false),
                mask: mask.as_ref(),
            }
        })
        .collect();
    Ok(serde_json::to_string(&File {
        schema: schema_for(&preset.layers),
        kind: preset.kind,
        name: &preset.name,
        meta: &preset.meta,
        layout: preset.layout.as_ref(),
        fps: preset.fps,
        brightness: preset.brightness,
        layers,
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{color::Rgb, effect::EffectKind};

    fn decode(text: &str) -> String {
        let mut bytes = Vec::new();
        let mut rest = text.as_bytes();
        while let Some((&first, tail)) = rest.split_first() {
            if first == b'%' {
                let hex = std::str::from_utf8(&tail[..2]).unwrap();
                bytes.push(u8::from_str_radix(hex, 16).unwrap());
                rest = &tail[2..];
            } else {
                bytes.push(first);
                rest = tail;
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    /// A preset that uses every field, with text a link would break on.
    fn full() -> Preset {
        Preset {
            kind: Kind::Profile,
            name: "Night & day #2 + é".into(),
            meta: Meta {
                author: Some("mika".into()),
                description: Some("100% pink?\nYes=yes".into()),
                tags: vec!["calm".into()],
                app: Some("1.2.0".into()),
            },
            layout: Some(LayoutRef {
                id: "wooting/60he-ansi".into(),
                name: Some("Wooting 60HE".into()),
            }),
            fps: Some(30),
            brightness: 0.5,
            layers: vec![
                Layer {
                    name: "Keys".into(),
                    opacity: 0.25,
                    blend: BlendMode::Add,
                    brightness: 0.75,
                    enabled: false,
                    mask: Some([KeyId::KeyW].into()),
                    ..Layer::new(EffectSpec::Paint {
                        keys: [(KeyId::KeyW, Rgb::WHITE)].into(),
                    })
                },
                Layer::new(EffectSpec::default_for(EffectKind::Wave)),
            ],
        }
    }

    /// `n` painted keys: the size of the link grows with it.
    fn painted(n: u16) -> Preset {
        let mut preset = full();
        preset.layers[0] = Layer::new(EffectSpec::Paint {
            keys: (0..n).map(|i| (KeyId::Grid(i), Rgb::WHITE)).collect(),
        });
        preset
    }

    fn parameters(url: &str) -> Vec<(&str, String)> {
        url.strip_prefix(SHARE_FORM_URL)
            .unwrap()
            .split('&')
            .skip(1)
            .map(|p| p.split_once('=').unwrap())
            .map(|(k, v)| (k, decode(v)))
            .collect()
    }

    #[test]
    fn the_link_carries_the_title_and_every_field_of_the_preset() {
        let preset = full();
        let ShareLink::Filled { url } = share_link(&preset).unwrap() else {
            panic!("a small preset fits a link");
        };
        let parameters = parameters(&url);
        assert_eq!(parameters[0], ("title", format!("Preset: {}", preset.name)));
        assert_eq!(parameters[1].0, "preset");
        let text = &parameters[1].1;
        assert!(!text.contains('\n'), "compact: {text}");
        assert_eq!(Preset::parse(text, ONLINE_PRESET_LIMIT).unwrap(), preset);
        // Nothing a browser or a shell would split the link on.
        assert!(!url.contains([' ', '"', '#', '{', '\n', '+']), "{url}");
    }

    #[test]
    fn a_link_over_the_limit_becomes_an_empty_form_and_the_text() {
        let mut filled = 0;
        let mut pasted = 0;
        for n in 1..=256 {
            match share_link(&painted(n)).unwrap() {
                ShareLink::Filled { url } => {
                    assert!(login_link_len(&url) <= LOGIN_LINK_LIMIT, "{n}");
                    assert_eq!(pasted, 0, "once too long, always too long");
                    filled = n;
                }
                ShareLink::Paste { url, text } => {
                    let parameters = parameters(&url);
                    assert_eq!(parameters.len(), 1, "only the title: {url}");
                    let back = Preset::parse(&text, ONLINE_PRESET_LIMIT).unwrap();
                    assert_eq!(back, painted(n));
                    pasted += 1;
                }
            }
        }
        assert!(filled > 0 && pasted > 0, "{filled} {pasted}");
    }

    #[test]
    fn the_login_link_is_measured_as_github_builds_it() {
        // `%` is encoded again, so is every reserved character of the address.
        assert_eq!(
            login_link_len("https://a/%22"),
            LOGIN_URL.len() + "https%3A%2F%2Fa%2F%2522".len()
        );
    }

    #[test]
    fn what_the_bot_refuses_gets_no_link() {
        let mut preset = full();
        preset.meta.author = Some("Lampkey".into());
        assert!(matches!(
            share_link(&preset),
            Err(PresetError::ReservedAuthor)
        ));
        preset.meta.author = None;
        preset.layout = None;
        assert!(matches!(
            share_link(&preset),
            Err(PresetError::LayoutMissing)
        ));
    }

    #[test]
    fn lampkey_is_reserved_in_any_case_spacing_and_lookalike_letters() {
        for taken in [
            "Lampkey",
            "LAMPKEY",
            " lampkey ",
            "Lamp key",
            "L a m p k e y",
            "Lamp\u{a0}key",
            "Lamp\u{2009}key",
            "Lamp\u{3164}key",
            "Lamp\u{2800}key",
            "Lamp\u{ad}key",
            "lamp-key.",
            "Ｌａｍｐｋｅｙ",
            "Lаmpkey",
            "Iampkey",
            "1ampkey",
        ] {
            assert!(is_reserved_author(taken), "{taken:?}");
        }
        for free in ["mika", "Lampkeys", "Lampkey fan", "lamp", "ключ"] {
            assert!(!is_reserved_author(free), "{free:?}");
        }
    }
}
