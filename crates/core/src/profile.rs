//! Profiles: an ordered stack of layers plus frame rate and brightness. One profile works on any
//! keyboard (keys are [`KeyId`]s). The IPC payloads that list and mark profiles are here too.
//!
//! Size limits are structural (see the `MAX_*` constants in `effect`), so a valid profile always
//! fits one IPC frame and [`PROFILE_JSON_LIMIT`] without measuring it.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    color::Rgb,
    effect::{EffectKind, EffectSpec, Layer, LayerError, MAX_LAYERS, MAX_NAME_CHARS},
    settings::FPS_CHOICES,
    text::valid_text,
};

/// `base` + `suffix`, with `base` cut so the result fits a profile name.
pub fn fit_name(base: &str, suffix: &str) -> String {
    let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
    let kept: String = base.chars().take(room).collect();
    format!("{}{suffix}", kept.trim_end())
}

/// Largest profile JSON (an imported file, a stored file) the daemon reads. The worst valid
/// profile pretty-printed is about 150 KB.
pub const PROFILE_JSON_LIMIT: usize = 256 * 1024;
/// The colour of the profile the daemon makes on first start (the accent blue); the GUI knows that profile by it.
pub const FIRST_COLOR: Rgb = Rgb::new(0x60, 0xb6, 0xfa);
/// Colors in [`ProfileSummary::colors`].
pub const STRIP_LEN: usize = 6;

/// Names a profile and its file (`profiles\<id>.json`), so it is restricted to 1 to 64 characters of
/// `A-Z a-z 0-9 - _`: an id from a GUI message can never leave the profiles folder.
/// The daemon makes ids (a UUID text); the GUI treats them as opaque.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct ProfileId(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a look id is 1 to 64 characters of letters, digits, '-' and '_', got {0:?}")]
pub struct ProfileIdError(String);

impl ProfileId {
    pub fn new(id: impl Into<String>) -> Result<Self, ProfileIdError> {
        let id = id.into();
        let ok = (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if ok {
            Ok(Self(id))
        } else {
            Err(ProfileIdError(id.chars().take(16).collect()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ProfileId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

/// A profile. `layers[0]` is the **top** layer (the first row of the layer list); the last layer is
/// drawn first, on black.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    pub layers: Vec<Layer>,
    /// Frame rate for animated effects: one of `FPS_CHOICES`. `None`: the settings' cap.
    pub fps: Option<u8>,
    /// 0.0 to 1.0, multiplied with the global brightness.
    pub brightness: f32,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ProfileError {
    #[error("the look name must have 1 to 64 characters and no control characters")]
    Name,
    #[error("a look has at most {MAX_LAYERS} layers, got {0}")]
    TooManyLayers(usize),
    #[error("fps {0} is not one of 15, 30, 60")]
    Fps(u8),
    #[error("brightness {0} must be between 0 and 1")]
    Brightness(f32),
    #[error("layer {}: {source}", .index + 1)]
    Layer {
        index: usize,
        #[source]
        source: LayerError,
    },
}

impl Profile {
    /// A new profile: one full-brightness static layer, settings' fps.
    pub fn new(id: ProfileId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            layers: vec![Layer::new(EffectSpec::default_for(EffectKind::Static))],
            fps: None,
            brightness: 1.0,
        }
    }

    pub fn validate(&self) -> Result<(), ProfileError> {
        if !valid_text(&self.name, 1, MAX_NAME_CHARS) {
            return Err(ProfileError::Name);
        }
        if self.layers.len() > MAX_LAYERS {
            return Err(ProfileError::TooManyLayers(self.layers.len()));
        }
        if let Some(fps) = self.fps
            && !FPS_CHOICES.contains(&fps)
        {
            return Err(ProfileError::Fps(fps));
        }
        if !(0.0..=1.0).contains(&self.brightness) {
            return Err(ProfileError::Brightness(self.brightness));
        }
        for (index, layer) in self.layers.iter().enumerate() {
            layer
                .validate()
                .map_err(|source| ProfileError::Layer { index, source })?;
        }
        Ok(())
    }

    /// True when a layer listens to key presses: the daemon keeps Raw Input registered only then.
    pub fn needs_input(&self) -> bool {
        self.layers.iter().any(Layer::needs_input)
    }

    /// Frame rate the profile asks for under the settings' cap. The engine also applies the device's max.
    pub fn effective_fps(&self, cap: u8) -> u8 {
        self.fps.map_or(cap, |fps| fps.min(cap))
    }

    pub fn summary(&self) -> ProfileSummary {
        ProfileSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            colors: self.color_strip(),
        }
    }

    /// Up to [`STRIP_LEN`] distinct colors for the Profiles list, top layer first.
    fn color_strip(&self) -> Vec<Rgb> {
        fn push(out: &mut Vec<Rgb>, color: Rgb) {
            if out.len() < STRIP_LEN && !out.contains(&color) {
                out.push(color);
            }
        }
        let mut out = Vec::new();
        for layer in self.layers.iter().filter(|l| l.enabled) {
            match &layer.effect {
                // Two painted colors at most, so one paint layer does not fill the strip.
                EffectSpec::Paint { keys } => {
                    keys.values().take(2).for_each(|c| push(&mut out, *c))
                }
                spec => spec
                    .colors()
                    .unwrap_or_default()
                    .iter()
                    .for_each(|c| push(&mut out, *c)),
            }
        }
        out
    }
}

/// One row of the Profiles list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSummary {
    pub id: ProfileId,
    pub name: String,
    /// The small color strip.
    pub colors: Vec<Rgb>,
}

/// Which profile is on the keyboards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveProfile {
    pub id: ProfileId,
    /// True while a `PreviewProfile` draft differs from the saved profile (the "Unsaved changes" marker).
    pub unsaved: bool,
}

/// Reply to `Request::ListProfiles`. Sorted by name (case-insensitive), then id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileList {
    pub profiles: Vec<ProfileSummary>,
    pub active: ActiveProfile,
    /// Profiles whose file is there and was not loaded (locked at the start, or from a newer version): not deleted.
    #[serde(default)]
    pub skipped: Vec<ProfileId>,
    /// The profiles folder itself could not be read: a profile that is not listed may still be there.
    #[serde(default)]
    pub unread: bool,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_is_cut_to_fit_its_suffix() {
        assert_eq!(super::fit_name("Desk", " copy"), "Desk copy");
        let long = super::fit_name(&"é".repeat(super::MAX_NAME_CHARS), " 2");
        assert_eq!(long.chars().count(), super::MAX_NAME_CHARS);
        assert!(long.ends_with(" 2"));
    }

    use std::collections::BTreeMap;

    use super::*;
    use crate::key::KeyId;

    fn id(s: &str) -> ProfileId {
        ProfileId::new(s).unwrap()
    }

    fn profile() -> Profile {
        Profile::new(id("0b9f5e0c-1d2e-4f3a-8b4c-5d6e7f809102"), "Gaming")
    }

    #[test]
    fn id_rules_keep_it_a_safe_file_name() {
        assert!(ProfileId::new("a").is_ok());
        assert!(ProfileId::new("0b9f5e0c-1d2e_4F").is_ok());
        assert!(ProfileId::new("x".repeat(64)).is_ok());
        for bad in [
            "",
            "x".repeat(65).as_str(),
            "..",
            "a/b",
            "a\\b",
            "a.json",
            "a b",
            "é",
            "con:",
        ] {
            assert!(ProfileId::new(bad).is_err(), "{bad:?}");
        }
        assert!(serde_json::from_str::<ProfileId>("\"../x\"").is_err());
        assert_eq!(serde_json::to_string(&id("abc")).unwrap(), "\"abc\"");
    }

    #[test]
    fn new_profile_is_valid_and_roundtrips() {
        let p = profile();
        assert_eq!(p.validate(), Ok(()));
        assert!(!p.needs_input());
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Profile>(&json).unwrap(), p);
    }

    #[test]
    fn validation_failures() {
        let bad = |f: &dyn Fn(&mut Profile)| {
            let mut p = profile();
            f(&mut p);
            p.validate()
        };
        assert_eq!(bad(&|p| p.name = "  ".into()), Err(ProfileError::Name));
        assert_eq!(bad(&|p| p.name = String::new()), Err(ProfileError::Name));
        assert_eq!(bad(&|p| p.name = "x".repeat(65)), Err(ProfileError::Name));
        assert_eq!(bad(&|p| p.name = "a\u{7}".into()), Err(ProfileError::Name));
        assert_eq!(bad(&|p| p.name = "é".repeat(64)), Ok(()));
        assert_eq!(bad(&|p| p.fps = Some(24)), Err(ProfileError::Fps(24)));
        assert_eq!(bad(&|p| p.fps = Some(60)), Ok(()));
        assert!(matches!(
            bad(&|p| p.brightness = 2.0),
            Err(ProfileError::Brightness(_))
        ));
        assert!(matches!(
            bad(&|p| p.brightness = f32::NAN),
            Err(ProfileError::Brightness(_))
        ));
        let layer = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        assert_eq!(bad(&|p| p.layers = vec![layer.clone(); 16]), Ok(()));
        assert_eq!(
            bad(&|p| p.layers = vec![]),
            Ok(()),
            "an empty stack is black"
        );
        assert_eq!(
            bad(&|p| p.layers = vec![layer.clone(); 17]),
            Err(ProfileError::TooManyLayers(17))
        );
        let err = bad(&|p| {
            p.layers = vec![layer.clone(), layer.clone()];
            p.layers[1].opacity = 3.0;
        })
        .unwrap_err();
        assert!(matches!(err, ProfileError::Layer { index: 1, .. }));
        assert!(err.to_string().starts_with("layer 2: strength"), "{err}");
    }

    #[test]
    fn needs_input_follows_active_reactive_layers() {
        let mut p = profile();
        p.layers
            .push(Layer::new(EffectSpec::default_for(EffectKind::Fade)));
        assert!(p.needs_input());
        p.layers[1].enabled = false;
        assert!(!p.needs_input());
    }

    #[test]
    fn effective_fps_is_under_the_cap() {
        let mut p = profile();
        assert_eq!(p.effective_fps(30), 30);
        p.fps = Some(60);
        assert_eq!(p.effective_fps(30), 30);
        p.fps = Some(15);
        assert_eq!(p.effective_fps(60), 15);
    }

    #[test]
    fn summary_strip_is_distinct_capped_and_top_first() {
        let green = Rgb::new(0, 255, 0);
        let mut p = profile();
        p.layers = vec![
            Layer::new(EffectSpec::Paint {
                keys: BTreeMap::from([
                    (KeyId::KeyA, green),
                    (KeyId::KeyW, green),
                    (KeyId::KeyD, Rgb::WHITE),
                ]),
            }),
            Layer::new(EffectSpec::default_for(EffectKind::Wave)),
        ];
        let s = p.summary();
        assert_eq!(s.name, "Gaming");
        assert_eq!(s.colors.len(), STRIP_LEN);
        assert_eq!(s.colors[0], green, "top layer first");
        assert_eq!(s.colors.iter().filter(|c| **c == green).count(), 1);
        p.layers.clear();
        assert!(p.summary().colors.is_empty());
    }
}
