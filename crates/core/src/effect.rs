//! Effect parameters and layers: the data a profile stores. The code that renders them is in the
//! `effects` crate (it depends on this one, so these types live here and IPC can carry them).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    color::Rgb,
    dial::{DialError, Dials},
    key::KeyId,
    scene::Scene,
    text::valid_text,
};

pub const MAX_LAYERS: usize = 16;
/// Per layer. A full board has about 126 keys; the rest is room for generic grids.
pub const MAX_PAINT_KEYS: usize = 256;
pub const MAX_MASK_KEYS: usize = 256;
/// Colors of one effect: at least one, at most this many.
pub const MIN_COLORS: usize = 1;
pub const MAX_COLORS: usize = 16;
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

/// What an effect is for in a look, from the ground up. A look, and every preset, stands on one base layer; the others
/// lie on top of it, in this order when they are added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// Lights the board on its own: the lowest layer.
    Base,
    /// Moves by itself and leaves keys clear: over a base.
    Animated,
    /// Answers to key presses and is dark without them: over a base.
    Reactive,
    /// Keys coloured by hand: over a base.
    Painted,
}

/// Which effect, without parameters. [`EffectKind::ALL`] holds every kind but the scenes, which [`Scene::ALL`] lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    Static,
    Paint,
    Breathing,
    Wave,
    Spectrum,
    Ripple,
    Fade,
    Scene(Scene),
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

    /// The name the screens show.
    pub fn label(self) -> &'static str {
        match self {
            EffectKind::Static => "Still",
            EffectKind::Paint => "Painted keys",
            EffectKind::Breathing => "Breathing",
            EffectKind::Wave => "Wave",
            EffectKind::Spectrum => "Colour cycle",
            EffectKind::Ripple => "Ripple",
            EffectKind::Fade => "Key fade",
            EffectKind::Scene(scene) => scene.label(),
        }
    }

    /// True for effects that listen to key presses (the picker shows the privacy note).
    pub fn needs_input(self) -> bool {
        match self {
            EffectKind::Scene(scene) => scene.needs_input(),
            kind => matches!(kind, EffectKind::Ripple | EffectKind::Fade),
        }
    }

    pub fn role(self) -> Role {
        match self {
            EffectKind::Static
            | EffectKind::Breathing
            | EffectKind::Wave
            | EffectKind::Spectrum => Role::Base,
            EffectKind::Ripple | EffectKind::Fade => Role::Reactive,
            EffectKind::Paint => Role::Painted,
            EffectKind::Scene(scene) => scene.role(),
        }
    }
}

fn default_speed() -> f32 {
    1.0
}

fn default_color() -> Vec<Rgb> {
    vec![Rgb::new(0xff, 0x8a, 0x3d)]
}

/// The Wave's colors when a file gives none (and the "Rainbow" quick fill). The last blends back into the first.
pub fn rainbow_palette() -> Vec<Rgb> {
    [
        "#ff0000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff",
    ]
    .map(|hex| hex.parse().expect("literal colors are valid"))
    .to_vec()
}

/// The Spectrum's colors when a file gives none: the rainbow at the 85 % saturation the effect always had.
pub fn spectrum_palette() -> Vec<Rgb> {
    [
        "#ff2626", "#ffff26", "#26ff26", "#26ffff", "#2626ff", "#ff26ff",
    ]
    .map(|hex| hex.parse().expect("literal colors are valid"))
    .to_vec()
}

fn is_right(direction: &Direction) -> bool {
    *direction == Direction::Right
}

/// Effect type and parameters. JSON: `{ "type": "wave", "speed": 1.0, ... }`; omitted parameters take
/// their default. Colors are `#rrggbb`. Keys are keyboard-independent ([`KeyId`]); a keyboard ignores keys it lacks.
///
/// Every effect but Paint takes `colors`, a list of [`MIN_COLORS`] to [`MAX_COLORS`] entries the user
/// edits; the effect decides only how they move and blend. `settings` holds the effect's own dials
/// ([EffectKind::dials]) that are not at their default, so they come and go with the effect.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectSpec {
    /// One color: every key. Several: a still gradient from the first to the last across the
    /// board, first color at the `direction`'s start (`Right`: the left edge).
    Static {
        colors: Vec<Rgb>,
        #[serde(default, skip_serializing_if = "is_right")]
        direction: Direction,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
    /// Listed keys opaque, the others transparent, so lower layers show through.
    Paint {
        #[serde(default)]
        keys: BTreeMap<KeyId, Rgb>,
    },
    /// One breath per color, in list order, fading through dark in between. Speed 1.0 is about one breath per 2.6 s.
    Breathing {
        colors: Vec<Rgb>,
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
    /// `colors` as a looping gradient (the last blends into the first) sweeping across the board in
    /// `direction`. Positions are normalized to the layout bounds, so a 60 % board and a full-size
    /// one show the same speed. One color is a solid band.
    Wave {
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default)]
        direction: Direction,
        #[serde(default = "rainbow_palette")]
        colors: Vec<Rgb>,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
    /// Every key the same color, blending through `colors` in order and looping.
    Spectrum {
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default = "spectrum_palette")]
        colors: Vec<Rgb>,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
    /// Reactive: a ring leaves each pressed key, taking `colors` in order from the key (first) to
    /// the edge of its reach (last).
    Ripple {
        colors: Vec<Rgb>,
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
    /// Reactive: a pressed key lights in the first color, stays lit while held, then blends to the
    /// last color while it fades.
    Fade {
        colors: Vec<Rgb>,
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
    /// A scene (`docs/ARCHITECTURE.md`, "Scenes"): the scene decides what `colors` and `direction`
    /// mean. A scene without a direction ignores it.
    Scene {
        scene: Scene,
        colors: Vec<Rgb>,
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default)]
        direction: Direction,
        #[serde(default, skip_serializing_if = "Dials::is_empty")]
        settings: Dials,
    },
}

impl EffectSpec {
    /// How a new layer of this effect lies on the ones under it. An Eclipse covers, since its disc is a shadow: in
    /// `Blend` a dark key shows what is below.
    pub fn default_blend(&self) -> BlendMode {
        match self.kind() {
            EffectKind::Scene(Scene::Eclipse) => BlendMode::Cover,
            _ => BlendMode::default(),
        }
    }

    pub fn kind(&self) -> EffectKind {
        match self {
            EffectSpec::Static { .. } => EffectKind::Static,
            EffectSpec::Paint { .. } => EffectKind::Paint,
            EffectSpec::Breathing { .. } => EffectKind::Breathing,
            EffectSpec::Wave { .. } => EffectKind::Wave,
            EffectSpec::Spectrum { .. } => EffectKind::Spectrum,
            EffectSpec::Ripple { .. } => EffectKind::Ripple,
            EffectSpec::Fade { .. } => EffectKind::Fade,
            EffectSpec::Scene { scene, .. } => EffectKind::Scene(*scene),
        }
    }

    /// The spec a new layer of `kind` starts with (the mockup's defaults).
    pub fn default_for(kind: EffectKind) -> Self {
        let colors = default_color();
        match kind {
            EffectKind::Static => EffectSpec::Static {
                colors,
                direction: Direction::Right,
                settings: Default::default(),
            },
            EffectKind::Paint => EffectSpec::Paint {
                keys: BTreeMap::new(),
            },
            EffectKind::Breathing => EffectSpec::Breathing {
                colors,
                speed: 1.0,
                settings: Default::default(),
            },
            EffectKind::Wave => EffectSpec::Wave {
                speed: 1.0,
                direction: Direction::Right,
                colors: rainbow_palette(),
                settings: Default::default(),
            },
            EffectKind::Spectrum => EffectSpec::Spectrum {
                speed: 1.0,
                colors: spectrum_palette(),
                settings: Default::default(),
            },
            EffectKind::Ripple => EffectSpec::Ripple {
                colors,
                speed: 1.0,
                settings: Default::default(),
            },
            EffectKind::Fade => EffectSpec::Fade {
                colors,
                speed: 1.0,
                settings: Default::default(),
            },
            EffectKind::Scene(scene) => EffectSpec::Scene {
                scene,
                colors: scene.default_colors(),
                speed: 1.0,
                direction: Direction::Right,
                settings: Default::default(),
            },
        }
    }

    /// A Static effect of one color.
    pub fn solid(color: Rgb) -> Self {
        EffectSpec::Static {
            colors: vec![color],
            direction: Direction::Right,
            settings: Default::default(),
        }
    }

    /// The user's color list; `None` for Paint, which has one color per key instead.
    pub fn colors(&self) -> Option<&[Rgb]> {
        match self {
            EffectSpec::Static { colors, .. }
            | EffectSpec::Breathing { colors, .. }
            | EffectSpec::Wave { colors, .. }
            | EffectSpec::Spectrum { colors, .. }
            | EffectSpec::Ripple { colors, .. }
            | EffectSpec::Fade { colors, .. }
            | EffectSpec::Scene { colors, .. } => Some(colors),
            EffectSpec::Paint { .. } => None,
        }
    }

    pub fn colors_mut(&mut self) -> Option<&mut Vec<Rgb>> {
        match self {
            EffectSpec::Static { colors, .. }
            | EffectSpec::Breathing { colors, .. }
            | EffectSpec::Wave { colors, .. }
            | EffectSpec::Spectrum { colors, .. }
            | EffectSpec::Ripple { colors, .. }
            | EffectSpec::Fade { colors, .. }
            | EffectSpec::Scene { colors, .. } => Some(colors),
            EffectSpec::Paint { .. } => None,
        }
    }

    /// The values of its dials that are not at their default; `None` for Paint, which has none.
    pub fn settings(&self) -> Option<&Dials> {
        match self {
            EffectSpec::Static { settings, .. }
            | EffectSpec::Breathing { settings, .. }
            | EffectSpec::Wave { settings, .. }
            | EffectSpec::Spectrum { settings, .. }
            | EffectSpec::Ripple { settings, .. }
            | EffectSpec::Fade { settings, .. }
            | EffectSpec::Scene { settings, .. } => Some(settings),
            EffectSpec::Paint { .. } => None,
        }
    }

    pub fn settings_mut(&mut self) -> Option<&mut Dials> {
        match self {
            EffectSpec::Static { settings, .. }
            | EffectSpec::Breathing { settings, .. }
            | EffectSpec::Wave { settings, .. }
            | EffectSpec::Spectrum { settings, .. }
            | EffectSpec::Ripple { settings, .. }
            | EffectSpec::Fade { settings, .. }
            | EffectSpec::Scene { settings, .. } => Some(settings),
            EffectSpec::Paint { .. } => None,
        }
    }

    pub fn needs_input(&self) -> bool {
        self.kind().needs_input()
    }

    fn validate(&self) -> Result<(), LayerError> {
        let speed = match self {
            EffectSpec::Breathing { speed, .. }
            | EffectSpec::Wave { speed, .. }
            | EffectSpec::Spectrum { speed, .. }
            | EffectSpec::Ripple { speed, .. }
            | EffectSpec::Fade { speed, .. }
            | EffectSpec::Scene { speed, .. } => Some(*speed),
            EffectSpec::Static { .. } | EffectSpec::Paint { .. } => None,
        };
        if let Some(speed) = speed
            && !(MIN_SPEED..=MAX_SPEED).contains(&speed)
        {
            return Err(LayerError::Speed(speed));
        }
        if let Some(colors) = self.colors()
            && !(MIN_COLORS..=MAX_COLORS).contains(&colors.len())
        {
            return Err(LayerError::Colors {
                effect: self.kind().label(),
                count: colors.len(),
            });
        }
        if let Some(settings) = self.settings() {
            settings
                .check(self.kind().dials())
                .map_err(|error| LayerError::Setting {
                    effect: self.kind().label(),
                    error,
                })?;
        }
        match self {
            EffectSpec::Paint { keys } if keys.len() > MAX_PAINT_KEYS => {
                Err(LayerError::PaintKeys(keys.len()))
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

/// How a layer meets the layers below it. What a layer draws is its light: its colour, times its brightness, times
/// the transparency the effect gives the key. The lowest visible layer has nothing below, so there every mode is `Blend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    /// A dark key shows what is below, a dim one mixes with it, a fully lit one hides it.
    #[default]
    Blend,
    /// Hides what is below, with its dark keys too.
    Cover,
    /// Adds its light to what is below.
    Add,
    /// The brighter of the two, channel by channel.
    Brightest,
    /// Gives what is below its colour. The light and the motion below stay.
    Tint,
    /// What is below shows only where this layer is lit.
    Reveal,
    /// What is below goes dark where this layer is lit.
    CutOut,
    /// The difference of the two: it stands out against any colour below.
    Contrast,
}

impl BlendMode {
    /// In the order of the menu.
    pub const ALL: [Self; 8] = [
        Self::Blend,
        Self::Cover,
        Self::Add,
        Self::Brightest,
        Self::Tint,
        Self::Reveal,
        Self::CutOut,
        Self::Contrast,
    ];

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One entry of a profile: an effect, how it blends and where it shows.
/// `blend` decides how it meets the layers below, `opacity` how much of that shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    /// Shown in the layer list; empty means the UI shows the effect's label.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub effect: EffectSpec,
    /// 0.0 to 1.0.
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "BlendMode::is_default")]
    pub blend: BlendMode,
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
    /// Full opacity and brightness, visible, no mask, no name, the effect's own blend.
    pub fn new(effect: EffectSpec) -> Self {
        let blend = effect.default_blend();
        Self {
            name: String::new(),
            effect,
            opacity: 1.0,
            blend,
            brightness: 1.0,
            enabled: true,
            mask: None,
        }
    }

    /// True when the layer will render (visible and not fully transparent).
    pub fn is_active(&self) -> bool {
        self.enabled && self.opacity > 0.0
    }

    /// Active, not dimmed to black and not masked to no key: it gives light as it is. A shared preset holds only such
    /// layers, and only such a one is taken out on its own: it would then play at the brightness, the strength and on
    /// the keys of whoever takes it, with a light nobody has seen.
    pub fn is_lit(&self) -> bool {
        self.is_active()
            && self.brightness > 0.0
            && self.mask.as_ref().is_none_or(|m| !m.is_empty())
    }

    pub fn needs_input(&self) -> bool {
        self.is_active() && self.effect.needs_input()
    }

    pub fn validate(&self) -> Result<(), LayerError> {
        if !valid_text(&self.name, 0, MAX_NAME_CHARS) {
            return Err(LayerError::Name);
        }
        for (what, v) in [("strength", self.opacity), ("brightness", self.brightness)] {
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

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LayerError {
    #[error("the layer name is over {MAX_NAME_CHARS} characters or has control characters")]
    Name,
    #[error("{what} {value} must be between 0 and 1")]
    Unit { what: &'static str, value: f32 },
    #[error("speed {0} must be between {MIN_SPEED} and {MAX_SPEED}")]
    Speed(f32),
    #[error("{effect} takes {MIN_COLORS} to {MAX_COLORS} colours, got {count}")]
    Colors { effect: &'static str, count: usize },
    #[error("a paint layer holds at most {MAX_PAINT_KEYS} keys, got {0}")]
    PaintKeys(usize),
    #[error("a mask holds at most {MAX_MASK_KEYS} keys, got {0}")]
    MaskKeys(usize),
    #[error("{effect}: {error}")]
    Setting {
        effect: &'static str,
        error: DialError,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn architecture_example_parses_with_defaults() {
        let json = r##"[
            { "effect": { "type": "wave", "speed": 1.0, "direction": "right",
                          "colors": ["#ff0000", "#0000ff"] }, "opacity": 1.0 },
            { "effect": { "type": "paint", "keys": { "KeyW": "#00ff00", "KeyA": "#00ff00" } } },
            { "effect": { "type": "ripple", "colors": ["#ffffff"], "speed": 2.0 }, "opacity": 0.8 }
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
        let json = serde_json::to_string(&Layer::new(EffectSpec::Static {
            colors: vec![Rgb::WHITE],
            direction: Direction::Right,
            settings: Default::default(),
        }))
        .unwrap();
        assert_eq!(
            json,
            r##"{"effect":{"type":"static","colors":["#ffffff"]},"opacity":1.0,"brightness":1.0,"enabled":true}"##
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
                what: "strength",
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
            with(&|l| l.effect = EffectSpec::Spectrum {
                speed: 0.0,
                colors: vec![Rgb::WHITE],
                settings: Default::default()
            }),
            Err(LayerError::Speed(0.0))
        );
        assert_eq!(
            with(&|l| l.effect = EffectSpec::Spectrum {
                speed: 4.5,
                colors: vec![Rgb::WHITE],
                settings: Default::default()
            }),
            Err(LayerError::Speed(4.5))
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

    #[test]
    fn every_colored_kind_takes_one_to_sixteen_colors() {
        for kind in EffectKind::ALL {
            let spec = EffectSpec::default_for(kind);
            assert_eq!(
                spec.colors().is_some(),
                kind != EffectKind::Paint,
                "{kind:?}"
            );
            if kind == EffectKind::Paint {
                continue;
            }
            let check = |n: usize| {
                let mut spec = spec.clone();
                *spec.colors_mut().unwrap() = vec![Rgb::new(1, 2, 3); n];
                Layer::new(spec).validate()
            };
            assert!(check(1).is_ok(), "{kind:?}");
            assert!(check(16).is_ok(), "{kind:?}");
            let expect = |count| {
                Err(LayerError::Colors {
                    effect: if kind == EffectKind::Static {
                        "Still"
                    } else {
                        kind.label()
                    },
                    count,
                })
            };
            assert_eq!(check(0), expect(0), "{kind:?}");
            assert_eq!(check(17), expect(17), "{kind:?}");
        }
        let err = LayerError::Colors {
            effect: "Wave",
            count: 17,
        };
        assert_eq!(err.to_string(), "Wave takes 1 to 16 colours, got 17");
    }

    #[test]
    fn a_scene_reads_validates_and_reports_its_kind() {
        let json = r##"{"type":"scene","scene":"water_drop","colors":["#00ff00"],"speed":1.0,"direction":"right"}"##;
        let spec: EffectSpec = serde_json::from_str(json).unwrap();
        assert_eq!(spec.kind(), EffectKind::Scene(Scene::WaterDrop));
        assert_eq!(serde_json::to_string(&spec).unwrap(), json);
        assert!(spec.needs_input());
        // Speed and direction have defaults, the colors do not.
        let short: EffectSpec =
            serde_json::from_str(r##"{"type":"scene","scene":"water_drop","colors":["#00ff00"]}"##)
                .unwrap();
        assert_eq!(short, spec);
        assert!(
            serde_json::from_str::<EffectSpec>(r#"{"type":"scene","scene":"nebula"}"#).is_err()
        );

        for &scene in Scene::ALL {
            let spec = EffectSpec::default_for(EffectKind::Scene(scene));
            assert_eq!(spec.colors().unwrap(), scene.default_colors());
            assert_eq!(spec.kind().label(), scene.label());
            assert_eq!(spec.needs_input(), scene.needs_input());
            assert!(Layer::new(spec.clone()).validate().is_ok(), "{scene:?}");
            let mut bad = spec.clone();
            bad.colors_mut().unwrap().clear();
            assert!(matches!(
                Layer::new(bad).validate(),
                Err(LayerError::Colors { count: 0, .. })
            ));
            let EffectSpec::Scene { colors, .. } = spec else {
                panic!("{scene:?}")
            };
            let fast = EffectSpec::Scene {
                scene,
                colors,
                speed: 4.5,
                direction: Direction::Right,
                settings: Default::default(),
            };
            assert_eq!(Layer::new(fast).validate(), Err(LayerError::Speed(4.5)));
        }
    }

    #[test]
    fn settings_are_written_only_when_set_and_checked_for_their_effect() {
        let json = r##"{"type":"wave","speed":1.0,"direction":"right","colors":["#ff0000"],"settings":{"dark":20.0}}"##;
        let spec: EffectSpec = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&spec).unwrap(), json);
        assert!(Layer::new(spec).validate().is_ok());
        // Another effect's setting.
        let other = json.replace("\"dark\"", "\"foam\"");
        let spec: EffectSpec = serde_json::from_str(&other).unwrap();
        assert_eq!(
            Layer::new(spec).validate().unwrap_err().to_string(),
            "Wave: there is no setting \"foam\""
        );
    }

    #[test]
    fn a_new_eclipse_covers() {
        let new = |scene| Layer::new(EffectSpec::default_for(EffectKind::Scene(scene))).blend;
        assert_eq!(new(Scene::Eclipse), BlendMode::Cover);
        assert_eq!(new(Scene::NightTrain), BlendMode::Blend);
    }

    #[test]
    fn static_direction_is_written_only_when_not_the_default() {
        let json = r##"{"type":"static","colors":["#ff0000","#0000ff"],"direction":"down"}"##;
        let spec: EffectSpec = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&spec).unwrap(), json);
        let plain: EffectSpec =
            serde_json::from_str(r##"{"type":"static","colors":["#ff0000"]}"##).unwrap();
        assert!(!serde_json::to_string(&plain).unwrap().contains("direction"));
    }

    #[test]
    fn color_lists_cross_ipc_in_order() {
        use crate::{
            ipc::{Request, read_frame, write_frame},
            profile::{Profile, ProfileId},
        };
        let mut p = Profile::new(ProfileId::new("p").unwrap(), "Colors");
        p.layers = EffectKind::ALL
            .into_iter()
            .map(|kind| {
                let mut spec = EffectSpec::default_for(kind);
                if let Some(colors) = spec.colors_mut() {
                    *colors = (0..16).map(|i| Rgb::new(i * 16, 255 - i, i)).collect();
                }
                Layer::new(spec)
            })
            .collect();
        let mut wire = Vec::new();
        write_frame(&mut wire, &Request::PreviewProfile(p.clone())).unwrap();
        let Request::PreviewProfile(back) = read_frame(&mut wire.as_slice()).unwrap() else {
            panic!("preview")
        };
        assert_eq!(back, p);
    }

    #[test]
    fn spectrum_and_wave_default_their_colors() {
        let spectrum: EffectSpec = serde_json::from_str(r#"{"type":"spectrum"}"#).unwrap();
        assert_eq!(spectrum, EffectSpec::default_for(EffectKind::Spectrum));
        assert_eq!(spectrum.colors().unwrap().len(), 6);
        // Today's hue 0 and 120 degrees at 85 % saturation.
        assert_eq!(spectrum.colors().unwrap()[0], Rgb::new(255, 38, 38));
        assert_eq!(spectrum.colors().unwrap()[2], Rgb::new(38, 255, 38));
    }
}
