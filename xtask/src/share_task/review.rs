//! What the bot decides about a shared preset: the file it would publish, or the reason it will not.
//!
//! The published file is written anew from the parsed preset, so nothing this build does not know travels with it.

use led_core::{
    preset::{
        MAX_SLUG_CHARS, ONLINE_PRESET_LIMIT, Preset, PresetError, PresetId, hidden_text,
        is_reserved_author, same_look,
    },
    text::slug,
};

use super::{form::read_form, lookalike};
use crate::{
    folder::SourceFile,
    presets_task::{
        check::{Checked, check_file},
        fits_index,
    },
};

/// A preset that may be published.
pub struct Accepted {
    pub id: PresetId,
    pub preset: Preset,
    /// The bytes of `presets/<id>.json`.
    pub file: Vec<u8>,
}

/// Judges the issue `body` against the presets already in the folder. The reason of a refusal is plain text that may
/// repeat words of the issue: show it only inside a code block.
pub fn review(body: &str, mut existing: Vec<Checked>) -> Result<Accepted, String> {
    let form = read_form(body);
    if !form.cc0 {
        return Err("Tick the box under Licence: a shared preset is released under CC0.".into());
    }
    if form.preset.trim().is_empty() {
        return Err("The field Preset is empty. Lampkey copied the preset: paste it there.".into());
    }
    let preset = Preset::parse(&form.preset, ONLINE_PRESET_LIMIT)
        .map_err(|e| format!("The preset could not be read: {e}"))?;
    // What nobody sees cannot be checked for flashes, and travels all the same.
    if let Some(at) = preset.layers.iter().position(|l| !l.is_active()) {
        return Err(format!(
            "Layer {} is switched off or has no strength. A shared preset holds only layers that show: switch it on \
             or delete it.",
            at + 1
        ));
    }
    preset.validate_for_sharing().map_err(|e| e.to_string())?;
    if let Some((what, c)) = hidden_text(&preset) {
        return Err(PresetError::HiddenText(what, u32::from(c)).to_string());
    }
    let claims = |a: &str| is_reserved_author(a) || lookalike::looks_like(a, "Lampkey");
    if preset.meta.author.as_deref().is_some_and(claims) {
        return Err(PresetError::ReservedAuthor.to_string());
    }
    if let Some(same) = existing.iter().find(|c| same_look(&c.preset, &preset)) {
        return Err(format!(
            "The same lighting is already in Presets, as \"{}\" ({}).",
            same.preset.name, same.id
        ));
    }
    if let Some(taken) = existing
        .iter()
        .find(|c| lookalike::looks_like(&c.preset.name, &preset.name))
    {
        return Err(format!(
            "Another preset is called that, or what reads like it: \"{}\" ({}). Change `name` in the preset.",
            taken.preset.name, taken.id
        ));
    }
    let id = free_id(&preset, &existing)?;
    let mut file = preset.to_json().map_err(|e| e.to_string())?.into_bytes();
    file.push(b'\n');
    let checked = check_file(&SourceFile {
        path: format!("{id}.json"),
        bytes: file.clone(),
    })?;
    let preset = checked.preset.clone();
    existing.push(checked);
    fits_index(&existing)?;
    Ok(Accepted { id, preset, file })
}

/// The slug of the name, or `preset`; a taken one gets `-2`, `-3` and so on. A number, not a refusal: names are
/// already unique, so only two names that shorten alike meet here, and the person cannot see file names.
fn free_id(preset: &Preset, existing: &[Checked]) -> Result<PresetId, String> {
    let base = match slug(&preset.name, MAX_SLUG_CHARS) {
        s if s.is_empty() => "preset".to_owned(),
        s => s,
    };
    for n in 1..=existing.len() + 1 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        // A slug is ASCII, so any byte is a boundary.
        let cut = base.len().min(MAX_SLUG_CHARS - suffix.len());
        let id = PresetId::new(
            preset.kind,
            format!("{}{suffix}", base[..cut].trim_end_matches('-')),
        )
        .map_err(|e| e.to_string())?;
        if existing.iter().all(|c| c.id != id) {
            return Ok(id);
        }
    }
    Err("no free file name".into())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{presets_task::check::check, share_task::form::CC0_SENTENCE};

    pub const WAVE: &str = r##"{"schema":2,"kind":"effect","name":"Harbour road","brightness":1.0,
        "meta":{"author":"mika"},"layers":[{"effect":{"type":"wave","colors":["#ff0000","#0000ff"]}}]}"##;

    /// The body of the form with `preset` in it, the box ticked.
    pub fn body(preset: &str) -> String {
        format!("### Preset\n\n```json\n{preset}\n```\n\n### Licence\n\n- [X] {CC0_SENTENCE}")
    }

    fn folder(files: &[(&str, &str)]) -> Vec<Checked> {
        let files: Vec<SourceFile> = files
            .iter()
            .map(|(path, json)| SourceFile {
                path: (*path).into(),
                bytes: json.as_bytes().to_vec(),
            })
            .collect();
        let (good, problems) = check(&files, &[]);
        assert!(problems.is_empty(), "{problems:?}");
        good
    }

    fn refused(preset: &str, existing: Vec<Checked>) -> String {
        review(&body(preset), existing)
            .err()
            .expect("the preset is refused")
    }

    #[test]
    fn a_good_preset_gets_a_file_written_anew() {
        // Unknown fields and a made-up schema number do not reach the file.
        let dressed = WAVE.replacen('{', "{\"ad\":\"http://example.com\",", 1);
        let accepted = review(&body(&dressed), Vec::new()).unwrap();
        assert_eq!(accepted.id.to_string(), "effect/harbour-road");
        let file = String::from_utf8(accepted.file.clone()).unwrap();
        assert!(
            !file.contains("example.com") && file.ends_with("}\n"),
            "{file}"
        );
        assert_eq!(
            Preset::parse(&file, ONLINE_PRESET_LIMIT).unwrap(),
            accepted.preset
        );
    }

    #[test]
    fn what_is_refused() {
        let none = Vec::new;
        let unticked = body(WAVE).replace("[X]", "[ ]");
        assert!(review(&unticked, none()).err().unwrap().contains("CC0"));
        assert!(refused("", none()).contains("empty"));
        assert!(refused("{", none()).contains("could not be read"));
        let huge = format!("{WAVE}{}", " ".repeat(ONLINE_PRESET_LIMIT));
        assert!(refused(&huge, none()).contains("byte limit"));
        let claimed = WAVE.replace("mika", "L a m p k e y");
        assert!(refused(&claimed, none()).contains("kept for the presets"));
        let painted = WAVE.replace(
            r##""type":"wave","colors":["#ff0000","#0000ff"]"##,
            r##""type":"paint","keys":{"KeyW":"#ffffff"}"##,
        );
        assert!(refused(&painted, none()).contains("must name the layout"));
        let far = painted.replace(
            "\"brightness\"",
            "\"layout\":{\"id\":\"wooting/nope\"},\"brightness\"",
        );
        assert!(refused(&far, none()).contains("not a known layout"));
    }

    #[test]
    fn a_copy_and_a_taken_name_are_refused() {
        let there = || folder(&[("effect/harbour-road.json", WAVE)]);
        let renamed = WAVE
            .replace("Harbour road", "Mine now")
            .replace("mika", "rr");
        assert!(refused(&renamed, there()).contains("same lighting"));
        let other_colour = WAVE.replace("#0000ff", "#00ff00");
        let said = refused(
            &other_colour.replace("Harbour road", "HARBOUR ROAD "),
            there(),
        );
        assert!(said.contains("\"Harbour road\""), "{said}");
        // A Cyrillic o and a, and no space: it reads the same.
        let alike = other_colour.replace("Harbour road", "Harb\u{043E}urr\u{043E}ad");
        assert!(refused(&alike, there()).contains("reads like it"));
    }

    #[test]
    fn what_cannot_be_seen_is_refused() {
        let none = Vec::new;
        for off in ["\"enabled\":false,", "\"opacity\":0.0,"] {
            let hidden = WAVE.replace(
                "\"effect\":{\"type\"",
                &format!("{off}\"effect\":{{\"type\""),
            );
            assert!(refused(&hidden, none()).contains("Layer 1"), "{off}");
        }
        let in_name = WAVE.replace("Harbour road", "Harbour\u{00AD} road");
        assert!(refused(&in_name, none()).contains("U+00AD"));
        let claimed = WAVE.replace("mika", "L\u{0430}mpkey");
        assert!(refused(&claimed, none()).contains("kept for the presets"));
    }

    #[test]
    fn a_taken_file_name_gets_a_number() {
        let there = folder(&[("effect/harbour-road.json", WAVE)]);
        let other = WAVE
            .replace("#0000ff", "#00ff00")
            .replace("Harbour road", "Harbour, road!");
        let accepted = review(&body(&other), there).unwrap();
        assert_eq!(accepted.id.to_string(), "effect/harbour-road-2");
        // A name without a letter of the alphabet, and one that fills the slug.
        let none = WAVE.replace("Harbour road", "夜");
        assert_eq!(
            review(&body(&none), Vec::new()).unwrap().id.to_string(),
            "effect/preset"
        );
        let long = "a".repeat(60);
        let first = WAVE.replace("Harbour road", &long);
        let there = folder(&[(&format!("effect/{}.json", "a".repeat(48)), &first)]);
        let second = other.replace("Harbour, road!", &format!("{long} b")[1..]);
        let id = review(&body(&second), there).unwrap().id;
        assert_eq!(id.to_string(), format!("effect/{}-2", "a".repeat(46)));
    }
}
