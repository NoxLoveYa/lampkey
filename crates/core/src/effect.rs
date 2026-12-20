//! Effect parameters and layers: the data a profile stores. The code that renders them is in the
//! `effects` crate (it depends on this one, so these types live here and IPC can carry them).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{color::Rgb, key::KeyId};

pub const MAX_LAYERS: usize = 16;
/// Per layer. A full board has about 126 keys; the rest is room for generic grids.
pub const MAX_PAINT_KEYS: usize = 256;
pub const MAX_MASK_KEYS: usize = 256;
pub const MIN_PALETTE: usize = 2;
pub const MAX_PALETTE: usize = 16;
pub const MAX_NAME_CHARS: usize = 64;
/// Speed is a multiplier: 1.0 is the effect's natural pace (the UI slider's middle).
pub const MIN_SPEED: f32 = 0.1;
pub const MAX_SPEED: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Left,
    #[default]
    Right,
    Up,
    Down,
}

/// Which effect, without parameters. The order of [`EffectKind::ALL`] is the order of the add-layer picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Static,
    Paint,
    Breathing,
    Wave,
    Spectrum,
    Ripple,
    Fade,
}

impl EffectKind {
    pub const ALL: [EffectKind; 7] = [
        EffectKind::Static,
        EffectKind::Paint,
        EffectKind::Breathing,
        EffectKind::Wave,
        EffectKind::Spectrum,
        EffectKind::Ripple,
        EffectKind::Fade,
    ];

    /// Picker label.
    pub fn label(self) -> &'static str {
        match self {
            EffectKind::Static => "Static color",
            EffectKind::Paint => "Per-key paint",
            EffectKind::Breathing => "Breathing",
            EffectKind::Wave => "Wave",
            EffectKind::Spectrum => "Spectrum cycle",
            EffectKind::Ripple => "Reactive ripple",
            EffectKind::Fade => "Reactive key fade",
        }
    }

    /// True for effects that listen to key presses (the picker shows the privacy note).
    pub fn needs_input(self) -> bool {
        matches!(self, EffectKind::Ripple | EffectKind::Fade)
    }
}

fn default_speed() -> f32 {
    1.0
}

/// Color stops of the Wave effect when a file gives none. The last stop blends back into the first.
pub fn rainbow_palette() -> Vec<Rgb> {
    [
        "#ff0000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff",
    ]
    .map(|hex| hex.parse().expect("literal colors are valid"))
    .to_vec()
}

/// Effect type and parameters. JSON: `{ "type": "wave", "speed": 1.0, ... }`; omitted parameters take
/// their default. Colors are `#rrggbb`. Keys are keyboard-independent ([`KeyId`]); a keyboard ignores keys it lacks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectSpec {
    /// Every key one color.
    Static { color: Rgb },
    /// Listed keys opaque, the others transparent, so lower layers show through.
    Paint {
        #[serde(default)]
        keys: BTreeMap<KeyId, Rgb>,
    },
    /// `color` fades in and out. Speed 1.0 is about one breath per 2.6 s.
    Breathing {
        color: Rgb,
        #[serde(default = "default_speed")]
        speed: f32,
    },
    /// A band of `palette` sweeping across the board in `direction`. Positions are normalized to the
    /// layout bounds, so a 60 % board and a full-size one show the same speed.
    Wave {
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default)]
        direction: Direction,
        #[serde(default = "rainbow_palette")]
        palette: Vec<Rgb>,
    },
    /// Every key the same hue, cycling through the rainbow.
    Spectrum {
        #[serde(default = "default_speed")]
        speed: f32,
    },
    /// Reactive: a ring of `color` leaves each pressed key.
    Ripple {
        color: Rgb,
        #[serde(default = "default_speed")]
        speed: f32,
    },
    /// Reactive: a pressed key lights in `color`, stays lit while held, then fades.
    Fade {
        color: Rgb,
        #[serde(default = "default_speed")]
        speed: f32,
    },
}

impl EffectSpec {
    pub fn kind(&self) -> EffectKind {
        match self {
            EffectSpec::Static { .. } => EffectKind::Static,
            EffectSpec::Paint { .. } => EffectKind::Paint,
            EffectSpec::Breathing { .. } => EffectKind::Breathing,
            EffectSpec::Wave { .. } => EffectKind::Wave,
            EffectSpec::Spectrum { .. } => EffectKind::Spectrum,
            EffectSpec::Ripple { .. } => EffectKind::Ripple,
            EffectSpec::Fade { .. } => EffectKind::Fade,
        }
    }

    /// The spec a new layer of `kind` starts with (the mockup's defaults).
    pub fn default_for(kind: EffectKind) -> Self {
        let color = Rgb::new(0xff, 0x8a, 0x3d);
        match kind {
            EffectKind::Static => EffectSpec::Static { color },
            EffectKind::Paint => EffectSpec::Paint {
                keys: BTreeMap::new(),
            },
            EffectKind::Breathing => EffectSpec::Breathing { color, speed: 1.0 },
            EffectKind::Wave => EffectSpec::Wave {
                speed: 1.0,
                direction: Direction::Right,
                palette: rainbow_palette(),
            },
            EffectKind::Spectrum => EffectSpec::Spectrum { speed: 1.0 },
            EffectKind::Ripple => EffectSpec::Ripple { color, speed: 1.0 },
            EffectKind::Fade => EffectSpec::Fade { color, speed: 1.0 },
        }
    }

    pub fn needs_input(&self) -> bool {
        self.kind().needs_input()
    }

    fn validate(&self) -> Result<(), LayerError> {
        let speed = match self {
            EffectSpec::Breathing { speed, .. }
            | EffectSpec::Wave { speed, .. }
            | EffectSpec::Spectrum { speed }
            | EffectSpec::Ripple { speed, .. }
            | EffectSpec::Fade { speed, .. } => Some(*speed),
            EffectSpec::Static { .. } | EffectSpec::Paint { .. } => None,
        };
        if let Some(speed) = speed
            && !(MIN_SPEED..=MAX_SPEED).contains(&speed)
        {
            return Err(LayerError::Speed(speed));
        }
        match self {
            EffectSpec::Paint { keys } if keys.len() > MAX_PAINT_KEYS => {
                Err(LayerError::PaintKeys(keys.len()))
            }
            EffectSpec::Wave { palette, .. }
                if !(MIN_PALETTE..=MAX_PALETTE).contains(&palette.len()) =>
            {
                Err(LayerError::Palette(palette.len()))
            }
            _ => Ok(()),
        }
    }
}

fn one() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

/// One entry of a profile: an effect, how it blends and where it shows.
/// Blending is "over": the layer's own transparency, times `opacity`, decides how much of it covers the layers below.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    /// Shown in the layer list; empty means the UI shows the effect's label.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub effect: EffectSpec,
    /// 0.0 to 1.0.
    #[serde(default = "one")]
    pub opacity: f32,
    /// 0.0 to 1.0, scales the layer's colors before blending.
    #[serde(default = "one")]
    pub brightness: f32,
    /// Hidden layers are not rendered and cost nothing.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// `Some`: the layer shows only on these keys (`Some` of none: nowhere). `None`: everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<BTreeSet<KeyId>>,
}

impl Layer {
    /// Full opacity and brightness, visible, no mask, no name.
    pub fn new(effect: EffectSpec) -> Self {
        Self {
            name: String::new(),
            effect,
            opacity: 1.0,
            brightness: 1.0,
            enabled: true,
            mask: None,
        }
    }

    /// True when the layer will render (visible and not fully transparent).
    pub fn is_active(&self) -> bool {
        self.enabled && self.opacity > 0.0
    }

    pub fn needs_input(&self) -> bool {
        self.is_active() && self.effect.needs_input()
    }

    pub fn validate(&self) -> Result<(), LayerError> {
        if !valid_text(&self.name, true) {
            return Err(LayerError::Name);
        }
        for (what, v) in [("opacity", self.opacity), ("brightness", self.brightness)] {
            if !(0.0..=1.0).contains(&v) {
                return Err(LayerError::Unit { what, value: v });
            }
        }
        if let Some(mask) = &self.mask
            && mask.len() > MAX_MASK_KEYS
        {
            return Err(LayerError::MaskKeys(mask.len()));
        }
        self.effect.validate()
    }
}

/// Names: at most [`MAX_NAME_CHARS`] characters, no control characters, and not blank unless `may_be_empty`.
pub(crate) fn valid_text(s: &str, may_be_empty: bool) -> bool {
    (may_be_empty || !s.trim().is_empty())
        && s.chars().count() <= MAX_NAME_CHARS
        && !s.chars().any(char::is_control)
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LayerError {
    #[error("the layer name is over {MAX_NAME_CHARS} characters or has control characters")]
    Name,
    #[error("{what} {value} must be between 0 and 1")]
    Unit { what: &'static str, value: f32 },
    #[error("speed {0} must be between {MIN_SPEED} and {MAX_SPEED}")]
    Speed(f32),
    #[error("a wave palette has {MIN_PALETTE} to {MAX_PALETTE} colors, got {0}")]
    Palette(usize),
    #[error("a paint layer holds at most {MAX_PAINT_KEYS} keys, got {0}")]
    PaintKeys(usize),
    #[error("a mask holds at most {MAX_MASK_KEYS} keys, got {0}")]
    MaskKeys(usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn architecture_example_parses_with_defaults() {
        let json = r##"[
            { "effect": { "type": "wave", "speed": 1.0, "direction": "right",
                          "palette": ["#ff0000", "#0000ff"] }, "opacity": 1.0 },
            { "effect": { "type": "paint", "keys": { "KeyW": "#00ff00", "KeyA": "#00ff00" } } },
            { "effect": { "type": "ripple", "color": "#ffffff", "speed": 2.0 }, "opacity": 0.8 }
        ]"##;
        let layers: Vec<Layer> = serde_json::from_str(json).unwrap();
        assert_eq!(layers.len(), 3);
        assert!(layers.iter().all(|l| l.enabled && l.brightness == 1.0));
        assert_eq!(layers[1].opacity, 1.0);
        assert_eq!(layers[2].opacity, 0.8);
        let EffectSpec::Paint { keys } = &layers[1].effect else {
            panic!("paint")
        };
        assert_eq!(keys[&KeyId::KeyW], Rgb::new(0, 255, 0));
        assert!(layers.iter().all(|l| l.validate().is_ok()));
    }

    #[test]
    fn omitted_parameters_take_defaults() {
        let spec: EffectSpec = serde_json::from_str(r#"{"type":"wave"}"#).unwrap();
        assert_eq!(spec, EffectSpec::default_for(EffectKind::Wave));
        let spec: EffectSpec = serde_json::from_str(r#"{"type":"paint"}"#).unwrap();
        assert_eq!(spec, EffectSpec::default_for(EffectKind::Paint));
        // A color has no default.
        assert!(serde_json::from_str::<EffectSpec>(r#"{"type":"static"}"#).is_err());
        assert!(serde_json::from_str::<EffectSpec>(r#"{"type":"laser"}"#).is_err());
    }

    #[test]
    fn every_kind_roundtrips_and_reports_its_kind() {
        for kind in EffectKind::ALL {
            let spec = EffectSpec::default_for(kind);
            assert_eq!(spec.kind(), kind);
            let json = serde_json::to_string(&spec).unwrap();
            assert_eq!(serde_json::from_str::<EffectSpec>(&json).unwrap(), spec);
            assert!(Layer::new(spec).validate().is_ok(), "{kind:?}");
            assert!(!kind.label().is_empty());
        }
    }

    #[test]
    fn only_reactive_kinds_need_input() {
        let reactive: Vec<_> = EffectKind::ALL
            .into_iter()
            .filter(|k| k.needs_input())
            .collect();
        assert_eq!(reactive, [EffectKind::Ripple, EffectKind::Fade]);
        let mut layer = Layer::new(EffectSpec::default_for(EffectKind::Ripple));
        assert!(layer.needs_input());
        layer.enabled = false;
        assert!(!layer.needs_input(), "a hidden layer does not listen");
        layer.enabled = true;
        layer.opacity = 0.0;
        assert!(!layer.needs_input(), "a transparent layer does not listen");
    }

    #[test]
    fn layer_json_is_short_when_default() {
        let json =
            serde_json::to_string(&Layer::new(EffectSpec::Static { color: Rgb::WHITE })).unwrap();
        assert_eq!(
            json,
            r##"{"effect":{"type":"static","color":"#ffffff"},"opacity":1.0,"brightness":1.0,"enabled":true}"##
        );
    }

    #[test]
    fn validation_failures() {
        let ok = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        let with = |f: &dyn Fn(&mut Layer)| {
            let mut l = ok.clone();
            f(&mut l);
            l.validate()
        };
        assert!(matches!(
            with(&|l| l.opacity = 1.5),
            Err(LayerError::Unit {
                what: "opacity",
                ..
            })
        ));
        assert!(matches!(
            with(&|l| l.opacity = f32::NAN),
            Err(LayerError::Unit { .. })
        ));
        assert!(matches!(
            with(&|l| l.brightness = -0.1),
            Err(LayerError::Unit {
                what: "brightness",
                ..
            })
        ));
        assert_eq!(with(&|l| l.name = "x".repeat(65)), Err(LayerError::Name));
        assert_eq!(with(&|l| l.name = "a\nb".into()), Err(LayerError::Name));
        assert_eq!(
            with(&|l| l.mask = Some((0..=255).map(KeyId::Grid).chain([KeyId::KeyA]).collect())),
            Err(LayerError::MaskKeys(257))
        );
        assert_eq!(
            with(&|l| l.effect = EffectSpec::Spectrum { speed: 0.0 }),
            Err(LayerError::Speed(0.0))
        );
        assert_eq!(
            with(&|l| l.effect = EffectSpec::Spectrum { speed: 4.5 }),
            Err(LayerError::Speed(4.5))
        );
        assert_eq!(
            with(&|l| l.effect = EffectSpec::Wave {
                speed: 1.0,
                direction: Direction::Up,
                palette: vec![Rgb::WHITE]
            }),
            Err(LayerError::Palette(1))
        );
        let big: BTreeMap<KeyId, Rgb> = (0..=255).map(|i| (KeyId::Grid(i), Rgb::WHITE)).collect();
        assert!(with(&|l| l.effect = EffectSpec::Paint { keys: big.clone() }).is_ok());
        let mut over = big;
        over.insert(KeyId::KeyA, Rgb::WHITE);
        assert_eq!(
            with(&|l| l.effect = EffectSpec::Paint { keys: over.clone() }),
            Err(LayerError::PaintKeys(257))
        );
    }
}
