//! What a preset that is not Lampkey's own is held to before it is published, besides its flashing: by the bot for
//! the form, and by `presets check` for a pull request.

use led_core::preset::{Preset, PresetError, PresetId, hidden_text, is_reserved_author, same_look};

use super::lookalike;

/// What the preset itself is refused for.
pub fn publishable(preset: &Preset) -> Result<(), String> {
    // A layer that gives no light travels unseen: whoever takes it out plays it with a light nobody has checked.
    if let Some(at) = preset.layers.iter().position(|l| !l.is_lit()) {
        return Err(format!(
            "Layer {} gives no light: it is switched off, its strength or brightness is 0, or its mask holds no key. \
             A shared preset holds only layers that give light: give it some or delete it.",
            at + 1
        ));
    }
    if preset.brightness <= 0.0 {
        return Err(
            "The brightness of the preset is 0, so it gives no light: raise `brightness`.".into(),
        );
    }
    if let Some((what, c)) = hidden_text(preset) {
        return Err(PresetError::HiddenText(what, u32::from(c)).to_string());
    }
    let claims = |a: &str| is_reserved_author(a) || lookalike::looks_like(a, "Lampkey");
    if preset.meta.author.as_deref().is_some_and(claims) {
        return Err(PresetError::ReservedAuthor.to_string());
    }
    Ok(())
}

/// Why `preset` cannot stand beside the `others`: the lighting of one of them, or a name that reads like one's.
pub fn taken<'a>(
    preset: &Preset,
    others: impl Iterator<Item = (&'a PresetId, &'a Preset)> + Clone,
) -> Option<String> {
    if let Some((id, same)) = others.clone().find(|o| same_look(o.1, preset)) {
        return Some(format!(
            "The same lighting is already in Presets, as \"{}\" ({id}).",
            same.name
        ));
    }
    let mut others = others;
    let (id, taken) = others.find(|o| lookalike::looks_like(&o.1.name, &preset.name))?;
    Some(format!(
        "Another preset is called that, or what reads like it: \"{}\" ({id}). Change `name` in the preset.",
        taken.name
    ))
}
